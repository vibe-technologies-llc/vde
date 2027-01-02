use std::thread;

use crate::{
    error::{Error, Result},
    picture::{Layout, Picture, PlaneView, Samples},
    score::{FrameScore, Planes, Report, Scene, Score, select_lowest_scenes},
};

const UHD_PIXELS: f64 = 3840.0 * 2160.0;
const FHD_PIXELS: f64 = 1920.0 * 1080.0;
const HIGH_RES_THRESHOLD: u64 = 2048 * 1152;
const LOW_RES_SMOOTH_THRESHOLD: u64 = 640 * 480;
const SECOND_ORDER_FPS: f64 = 32.0;
const DEFAULT_WORST_SCENES: usize = 5;

#[derive(Clone, Copy)]
struct Rect {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
}

enum ActivityPlane {
    Bytes(Vec<u8>),
    Words(Vec<u16>),
}

impl ActivityPlane {
    fn from_picture(picture: Picture<'_>, high_res: bool) -> Self {
        let size = picture.layout().size;

        match (picture.samples(), high_res) {
            (Samples::Bytes(planes), false) => {
                let mut out = Vec::with_capacity(size.width * size.height);

                for row in 0..size.height {
                    let start = row * planes.y.stride;

                    out.extend_from_slice(&planes.y.data[start..start + size.width]);
                }

                Self::Bytes(out)
            }

            (Samples::Words(planes), false) => {
                let mut out = Vec::with_capacity(size.width * size.height);

                for row in 0..size.height {
                    let start = row * planes.y.stride;

                    out.extend_from_slice(&planes.y.data[start..start + size.width]);
                }

                Self::Words(out)
            }

            (Samples::Bytes(planes), true) => {
                Self::Words(downsample_bytes(planes.y, size.width, size.height))
            }

            (Samples::Words(planes), true) => {
                Self::Words(downsample_words(planes.y, size.width, size.height))
            }
        }
    }
}

#[derive(Clone, Copy)]
enum PlaneSlice<'a> {
    Bytes(PlaneView<'a, u8>),
    Words(PlaneView<'a, u16>),
}

impl<'a> PlaneSlice<'a> {
    fn from_activity(plane: &'a ActivityPlane, width: usize) -> Self {
        match plane {
            ActivityPlane::Bytes(data) => Self::Bytes(PlaneView::new(data, width)),
            ActivityPlane::Words(data) => Self::Words(PlaneView::new(data, width)),
        }
    }

    fn from_picture_luma(picture: Picture<'a>) -> Self {
        match picture.samples() {
            Samples::Bytes(planes) => Self::Bytes(planes.y),
            Samples::Words(planes) => Self::Words(planes.y),
        }
    }
}

#[derive(Clone, Copy)]
struct History<'a> {
    cur: PlaneSlice<'a>,
    prev1: Option<PlaneSlice<'a>>,
    prev2: Option<PlaneSlice<'a>>,
}

#[derive(Clone, Copy)]
struct Params {
    layout: Layout,
    fps: f64,
    block_size: usize,
    high_res: bool,
    smooth_neighbors: bool,
    act_width: usize,
    act_height: usize,
    act_block: usize,
    second_order: bool,
    a_min: f64,
    a_pic_sqrt: f64,
    max_sq: f64,
    luma_pixels: f64,
    chroma_pixels: f64,
}

impl Params {
    fn new(layout: Layout, fps: f64) -> Result<Self> {
        if !fps.is_finite() || fps <= 0.0 {
            return Err(Error::InvalidRate(fps));
        }

        let width = layout.size.width;
        let height = layout.size.height;

        let pixels_u64 = (width as u64).saturating_mul(height as u64);
        let pixels = (width as f64) * (height as f64);
        let ratio = (pixels / UHD_PIXELS).sqrt();
        let block_size = 4 * (32.0 * ratio + 0.5).floor() as usize;
        let high_res = pixels_u64 > HIGH_RES_THRESHOLD;
        let smooth_neighbors = pixels_u64 <= LOW_RES_SMOOTH_THRESHOLD;

        let (act_width, act_height, act_block) = if high_res {
            (width / 2, height / 2, block_size / 2)
        } else {
            (width, height, block_size)
        };
        let bits = layout.depth.bits();
        let a_min = f64::from(1_u32 << (bits - 6));
        let a_pic_sqrt = f64::from(1_u32 << (bits - 2)) * (FHD_PIXELS / pixels).powf(0.25);
        let max_val = f64::from(layout.depth.max_sample());
        let chroma = layout.chroma_size();

        Ok(Self {
            layout,
            fps,
            block_size,
            high_res,
            smooth_neighbors,
            act_width,
            act_height,
            act_block,
            second_order: fps >= SECOND_ORDER_FPS,
            a_min,
            a_pic_sqrt,
            max_sq: max_val * max_val,
            luma_pixels: pixels,
            chroma_pixels: chroma.pixels() as f64,
        })
    }

    fn plane_score(&self, wsse: f64, pixels: f64) -> Score {
        if wsse == 0.0 {
            Score::Equal
        } else {
            Score::Value(10.0 * ((self.max_sq * pixels) / wsse).log10())
        }
    }

    fn combined_from_wmse(&self, wmse: Planes<f64>) -> Score {
        let weighted = (6.0 * wmse.y + wmse.u + wmse.v) / 8.0;

        if weighted == 0.0 {
            Score::Equal
        } else {
            Score::Value(10.0 * (self.max_sq / weighted).log10())
        }
    }

    fn frame_score(&self, wsse: Planes<f64>) -> FrameScore {
        let planes = Planes {
            y: self.plane_score(wsse.y, self.luma_pixels),
            u: self.plane_score(wsse.u, self.chroma_pixels),
            v: self.plane_score(wsse.v, self.chroma_pixels),
        };
        let combined = self.combined_from_wmse(Planes {
            y: wsse.y / self.luma_pixels,
            u: wsse.u / self.chroma_pixels,
            v: wsse.v / self.chroma_pixels,
        });

        FrameScore { planes, combined }
    }
}

pub struct Xpsnr {
    params: Params,
    prev1: Option<ActivityPlane>,
    prev2: Option<ActivityPlane>,
    frames: Vec<FrameScore>,
    sqrt_wsse: Vec<Planes<f64>>,
    sum_sqrt_wsse: Planes<f64>,
}

impl Xpsnr {
    pub fn new(layout: Layout, fps: f64) -> Result<Self> {
        let params = Params::new(layout, fps)?;

        Ok(Self {
            params,
            prev1: None,
            prev2: None,
            frames: Vec::new(),
            sqrt_wsse: Vec::new(),
            sum_sqrt_wsse: Planes {
                y: 0.0,
                u: 0.0,
                v: 0.0,
            },
        })
    }

    pub fn layout(&self) -> Layout {
        self.params.layout
    }

    pub fn fps(&self) -> f64 {
        self.params.fps
    }

    pub fn len(&self) -> usize {
        self.frames.len()
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    pub fn push(&mut self, original: Picture<'_>, coded: Picture<'_>) -> Result<FrameScore> {
        self.params.layout.check_matches(original.layout())?;
        self.params.layout.check_matches(coded.layout())?;

        let current = ActivityPlane::from_picture(original, self.params.high_res);
        let history = History {
            cur: PlaneSlice::from_activity(&current, self.params.act_width),
            prev1: self
                .prev1
                .as_ref()
                .map(|p| PlaneSlice::from_activity(p, self.params.act_width)),
            prev2: self
                .prev2
                .as_ref()
                .map(|p| PlaneSlice::from_activity(p, self.params.act_width)),
        };

        let wsse = measure_frame(&self.params, history, original, coded);
        let score = self.record_wsse(wsse);

        if self.params.second_order {
            self.prev2 = self.prev1.take();
        }

        self.prev1 = Some(current);

        Ok(score)
    }

    pub fn push_batch(&mut self, pairs: &[(Picture<'_>, Picture<'_>)]) -> Result<Vec<FrameScore>> {
        if pairs.is_empty() {
            return Ok(Vec::new());
        }

        for &(original, coded) in pairs {
            self.params.layout.check_matches(original.layout())?;
            self.params.layout.check_matches(coded.layout())?;
        }

        if pairs.len() == 1 {
            let (original, coded) = pairs[0];

            let score = self.push(original, coded)?;

            return Ok(vec![score]);
        }

        let params = self.params;
        let workers = thread::available_parallelism()
            .map(usize::from)
            .unwrap_or(1)
            .min(pairs.len());

        let wsse_list = if params.high_res {
            let downsampled = downsample_batch(pairs, params, workers);
            let result = evaluate_batch_from_activities(
                pairs,
                &downsampled,
                self.prev1.as_ref(),
                self.prev2.as_ref(),
                params,
                workers,
            );
            let count = downsampled.len();

            if params.second_order {
                let mut iter = downsampled.into_iter().skip(count.saturating_sub(2));

                if count >= 2 {
                    self.prev2 = iter.next();
                    self.prev1 = iter.next();
                } else {
                    self.prev2 = self.prev1.take();
                    self.prev1 = iter.next();
                }
            } else {
                self.prev1 = downsampled.into_iter().last();
            }

            result
        } else {
            let result = evaluate_batch_direct(
                pairs,
                self.prev1.as_ref(),
                self.prev2.as_ref(),
                params,
                workers,
            );
            let count = pairs.len();

            if params.second_order {
                if count >= 2 {
                    self.prev2 = Some(ActivityPlane::from_picture(pairs[count - 2].0, false));
                    self.prev1 = Some(ActivityPlane::from_picture(pairs[count - 1].0, false));
                } else {
                    self.prev2 = self.prev1.take();
                    self.prev1 = Some(ActivityPlane::from_picture(pairs[count - 1].0, false));
                }
            } else {
                self.prev1 = Some(ActivityPlane::from_picture(pairs[count - 1].0, false));
            }

            result
        };

        let mut scores = Vec::with_capacity(wsse_list.len());

        for wsse in wsse_list {
            scores.push(self.record_wsse(wsse));
        }

        Ok(scores)
    }

    pub fn lowest_scenes(&self, limit: usize) -> Vec<Scene> {
        if self.sqrt_wsse.is_empty() || limit == 0 {
            return Vec::new();
        }

        let count = self.sqrt_wsse.len();
        let window = (self.params.fps.round().max(1.0) as usize).min(count);
        let mut prefix_y = Vec::with_capacity(count + 1);
        let mut prefix_u = Vec::with_capacity(count + 1);
        let mut prefix_v = Vec::with_capacity(count + 1);

        prefix_y.push(0.0);
        prefix_u.push(0.0);
        prefix_v.push(0.0);

        for item in &self.sqrt_wsse {
            prefix_y.push(prefix_y.last().copied().unwrap_or(0.0) + item.y);
            prefix_u.push(prefix_u.last().copied().unwrap_or(0.0) + item.u);
            prefix_v.push(prefix_v.last().copied().unwrap_or(0.0) + item.v);
        }

        let inv_window = 1.0 / (window as f64);
        let mut windows = Vec::with_capacity(count - window + 1);

        for start in 0..=count - window {
            let end = start + window;
            let mean_y = (prefix_y[end] - prefix_y[start]) * inv_window;
            let mean_u = (prefix_u[end] - prefix_u[start]) * inv_window;
            let mean_v = (prefix_v[end] - prefix_v[start]) * inv_window;

            let wmse = Planes {
                y: (mean_y * mean_y) / self.params.luma_pixels,
                u: (mean_u * mean_u) / self.params.chroma_pixels,
                v: (mean_v * mean_v) / self.params.chroma_pixels,
            };

            windows.push((start, end, self.params.combined_from_wmse(wmse)));
        }

        select_lowest_scenes(&windows, limit)
    }

    pub fn report(&self) -> Result<Report> {
        self.report_with_scenes(DEFAULT_WORST_SCENES)
    }

    pub fn report_with_scenes(&self, worst_scenes: usize) -> Result<Report> {
        if self.frames.is_empty() {
            return Err(Error::NoPictures);
        }

        let inv_count = 1.0 / (self.frames.len() as f64);
        let mean_y = self.sum_sqrt_wsse.y * inv_count;
        let mean_u = self.sum_sqrt_wsse.u * inv_count;
        let mean_v = self.sum_sqrt_wsse.v * inv_count;
        let wsse_y = mean_y * mean_y;
        let wsse_u = mean_u * mean_u;
        let wsse_v = mean_v * mean_v;

        let overall = Planes {
            y: self.params.plane_score(wsse_y, self.params.luma_pixels),
            u: self.params.plane_score(wsse_u, self.params.chroma_pixels),
            v: self.params.plane_score(wsse_v, self.params.chroma_pixels),
        };
        let combined = self.params.combined_from_wmse(Planes {
            y: wsse_y / self.params.luma_pixels,
            u: wsse_u / self.params.chroma_pixels,
            v: wsse_v / self.params.chroma_pixels,
        });

        Ok(Report {
            frames: self.frames.clone(),
            overall,
            combined,
            lowest_scenes: self.lowest_scenes(worst_scenes),
        })
    }

    fn record_wsse(&mut self, wsse: Planes<f64>) -> FrameScore {
        let score = self.params.frame_score(wsse);
        let roots = Planes {
            y: wsse.y.sqrt(),
            u: wsse.u.sqrt(),
            v: wsse.v.sqrt(),
        };

        self.sum_sqrt_wsse.y += roots.y;
        self.sum_sqrt_wsse.u += roots.u;
        self.sum_sqrt_wsse.v += roots.v;
        self.sqrt_wsse.push(roots);
        self.frames.push(score);

        score
    }
}

pub fn measure(layout: Layout, fps: f64, pairs: &[(Picture<'_>, Picture<'_>)]) -> Result<Report> {
    let mut xpsnr = Xpsnr::new(layout, fps)?;

    xpsnr.push_batch(pairs)?;
    xpsnr.report()
}

pub fn block_size_for(width: usize, height: usize) -> usize {
    let pixels = (width as f64) * (height as f64);
    let ratio = (pixels / UHD_PIXELS).sqrt();

    4 * (32.0 * ratio + 0.5).floor() as usize
}

fn downsample_batch(
    pairs: &[(Picture<'_>, Picture<'_>)],
    params: Params,
    workers: usize,
) -> Vec<ActivityPlane> {
    let count = pairs.len();
    let chunk_size = count.div_ceil(workers);
    let mut slots: Vec<Option<ActivityPlane>> = (0..count).map(|_| None).collect();

    thread::scope(|scope| {
        for (chunk_index, slot_chunk) in slots.chunks_mut(chunk_size).enumerate() {
            let base = chunk_index * chunk_size;

            scope.spawn(move || {
                for (offset, slot) in slot_chunk.iter_mut().enumerate() {
                    let original = pairs[base + offset].0;

                    *slot = Some(ActivityPlane::from_picture(original, params.high_res));
                }
            });
        }
    });

    slots.into_iter().map(Option::unwrap).collect()
}

fn evaluate_batch_from_activities(
    pairs: &[(Picture<'_>, Picture<'_>)],
    activities: &[ActivityPlane],
    saved_prev1: Option<&ActivityPlane>,
    saved_prev2: Option<&ActivityPlane>,
    params: Params,
    workers: usize,
) -> Vec<Planes<f64>> {
    let count = pairs.len();
    let chunk_size = count.div_ceil(workers);
    let mut out = vec![
        Planes {
            y: 0.0,
            u: 0.0,
            v: 0.0,
        };
        count
    ];

    thread::scope(|scope| {
        for (chunk_index, out_chunk) in out.chunks_mut(chunk_size).enumerate() {
            let base = chunk_index * chunk_size;

            scope.spawn(move || {
                for (offset, slot) in out_chunk.iter_mut().enumerate() {
                    let index = base + offset;
                    let history = History {
                        cur: PlaneSlice::from_activity(&activities[index], params.act_width),
                        prev1: if index >= 1 {
                            Some(PlaneSlice::from_activity(
                                &activities[index - 1],
                                params.act_width,
                            ))
                        } else {
                            saved_prev1.map(|p| PlaneSlice::from_activity(p, params.act_width))
                        },
                        prev2: if index >= 2 {
                            Some(PlaneSlice::from_activity(
                                &activities[index - 2],
                                params.act_width,
                            ))
                        } else if index == 1 {
                            saved_prev1.map(|p| PlaneSlice::from_activity(p, params.act_width))
                        } else {
                            saved_prev2.map(|p| PlaneSlice::from_activity(p, params.act_width))
                        },
                    };
                    let (original, coded) = pairs[index];

                    *slot = measure_frame(&params, history, original, coded);
                }
            });
        }
    });

    out
}

fn evaluate_batch_direct(
    pairs: &[(Picture<'_>, Picture<'_>)],
    saved_prev1: Option<&ActivityPlane>,
    saved_prev2: Option<&ActivityPlane>,
    params: Params,
    workers: usize,
) -> Vec<Planes<f64>> {
    let count = pairs.len();
    let chunk_size = count.div_ceil(workers);
    let mut out = vec![
        Planes {
            y: 0.0,
            u: 0.0,
            v: 0.0,
        };
        count
    ];

    thread::scope(|scope| {
        for (chunk_index, out_chunk) in out.chunks_mut(chunk_size).enumerate() {
            let base = chunk_index * chunk_size;

            scope.spawn(move || {
                for (offset, slot) in out_chunk.iter_mut().enumerate() {
                    let index = base + offset;
                    let history = History {
                        cur: PlaneSlice::from_picture_luma(pairs[index].0),
                        prev1: if index >= 1 {
                            Some(PlaneSlice::from_picture_luma(pairs[index - 1].0))
                        } else {
                            saved_prev1.map(|p| PlaneSlice::from_activity(p, params.act_width))
                        },
                        prev2: if index >= 2 {
                            Some(PlaneSlice::from_picture_luma(pairs[index - 2].0))
                        } else if index == 1 {
                            saved_prev1.map(|p| PlaneSlice::from_activity(p, params.act_width))
                        } else {
                            saved_prev2.map(|p| PlaneSlice::from_activity(p, params.act_width))
                        },
                    };
                    let (original, coded) = pairs[index];

                    *slot = measure_frame(&params, history, original, coded);
                }
            });
        }
    });

    out
}

fn measure_frame(
    params: &Params,
    history: History<'_>,
    original: Picture<'_>,
    coded: Picture<'_>,
) -> Planes<f64> {
    let width = params.layout.size.width;
    let height = params.layout.size.height;
    let chroma = params.layout.chroma_size();

    if params.block_size < 4 {
        let luma = Rect {
            x: 0,
            y: 0,
            w: width,
            h: height,
        };
        let uv = Rect {
            x: 0,
            y: 0,
            w: chroma.width,
            h: chroma.height,
        };

        let (sse_y, sse_u, sse_v) = block_sse(original, coded, luma, uv);

        return Planes {
            y: sse_y as f64,
            u: sse_u as f64,
            v: sse_v as f64,
        };
    }

    let blk = params.block_size;
    let nbx = width.div_ceil(blk);
    let nby = height.div_ceil(blk);

    let mut raw = vec![params.a_min; nbx * nby];

    let orig_luma = PlaneSlice::from_picture_luma(original);

    for gy in 0..nby {
        let by = gy * blk;
        let bh = blk.min(height - by);
        let aby = if params.high_res { by / 2 } else { by };
        let abh = params.act_block.min(params.act_height.saturating_sub(aby));

        for gx in 0..nbx {
            let bx = gx * blk;
            let bw = blk.min(width - bx);
            let abx = if params.high_res { bx / 2 } else { bx };
            let abw = params.act_block.min(params.act_width.saturating_sub(abx));

            let act_area = Rect {
                x: abx,
                y: aby,
                w: abw,
                h: abh,
            };
            let full_area = Rect {
                x: bx,
                y: by,
                w: bw,
                h: bh,
            };

            raw[gy * nbx + gx] = block_activity(params, history, orig_luma, act_area, full_area);
        }
    }

    let (shift_x, shift_y) = params.layout.subsampling.shifts();
    let cblk_x = blk >> shift_x;
    let cblk_y = blk >> shift_y;
    let mut wsse_y = 0.0;
    let mut wsse_u = 0.0;
    let mut wsse_v = 0.0;

    for gy in 0..nby {
        let by = gy * blk;
        let bh = blk.min(height - by);
        let cby = by >> shift_y;
        let cbh = cblk_y.min(chroma.height.saturating_sub(cby));

        for gx in 0..nbx {
            let bx = gx * blk;
            let bw = blk.min(width - bx);
            let cbx = bx >> shift_x;
            let cbw = cblk_x.min(chroma.width.saturating_sub(cbx));
            let act = if params.smooth_neighbors {
                let smoothed = smoothed_activity(&raw, nbx, gx, gy);

                raw[gy * nbx + gx] = smoothed;
                smoothed
            } else {
                raw[gy * nbx + gx]
            };

            let weight = params.a_pic_sqrt / act;
            let luma = Rect {
                x: bx,
                y: by,
                w: bw,
                h: bh,
            };
            let uv = Rect {
                x: cbx,
                y: cby,
                w: cbw,
                h: cbh,
            };

            let (sse_y, sse_u, sse_v) = block_sse(original, coded, luma, uv);

            wsse_y += weight * (sse_y as f64);
            wsse_u += weight * (sse_u as f64);
            wsse_v += weight * (sse_v as f64);
        }
    }

    Planes {
        y: wsse_y,
        u: wsse_u,
        v: wsse_v,
    }
}

fn smoothed_activity(raw: &[f64], nbx: usize, gx: usize, gy: usize) -> f64 {
    let center = raw[gy * nbx + gx];
    let mut min_nbr = f64::INFINITY;

    if gy > 0 {
        min_nbr = min_nbr.min(raw[(gy - 1) * nbx + gx]);
    }

    if gx > 0 {
        min_nbr = min_nbr.min(raw[gy * nbx + gx - 1]);
    }

    if gx + 1 < nbx {
        min_nbr = min_nbr.min(raw[gy * nbx + gx + 1]);
    }

    if min_nbr.is_finite() {
        center.max(min_nbr)
    } else {
        center
    }
}

fn block_activity(
    params: &Params,
    history: History<'_>,
    orig_luma: PlaneSlice<'_>,
    act_area: Rect,
    full_area: Rect,
) -> f64 {
    if act_area.w == 0 || act_area.h == 0 {
        return params.a_min;
    }

    let (s_sum, s_cnt) = if params.high_res {
        spatial_activity_uhd(
            orig_luma,
            params.layout.size.width,
            params.layout.size.height,
            full_area,
        )
    } else {
        spatial_activity(history.cur, params.act_width, params.act_height, act_area)
    };
    let t_sum = temporal_activity(history, act_area, params.second_order);
    let scale = if params.high_res { 0.25 } else { 1.0 };

    let s_act = if s_cnt > 0 {
        ((s_sum as f64) * scale) / (s_cnt as f64)
    } else {
        0.0
    };
    let t_act = (2.0 * (t_sum as f64) * scale) / ((act_area.w * act_area.h) as f64);

    (s_act + t_act).max(params.a_min)
}

fn spatial_activity_uhd(
    plane: PlaneSlice<'_>,
    width: usize,
    height: usize,
    area: Rect,
) -> (u64, usize) {
    let x_start = area.x.max(2);
    let x_start = x_start + (x_start & 1);
    let x_end = (area.x + area.w).min(width.saturating_sub(3));
    let y_start = area.y.max(2);
    let y_start = y_start + (y_start & 1);
    let y_end = (area.y + area.h).min(height.saturating_sub(3));

    if x_start >= x_end || y_start >= y_end {
        return (0, 0);
    }

    let nx = (x_end - x_start).div_ceil(2);
    let ny = (y_end - y_start).div_ceil(2);

    let inner = Rect {
        x: x_start,
        y: y_start,
        w: nx,
        h: ny,
    };
    let sum = match plane {
        PlaneSlice::Bytes(view) => spatial_uhd_bytes(view, inner),
        PlaneSlice::Words(view) => spatial_uhd_words(view, inner),
    };

    (sum, nx * ny)
}

fn spatial_uhd_bytes(view: PlaneView<'_, u8>, cells: Rect) -> u64 {
    let data = view.data;
    let s = view.stride;
    let x0 = cells.x - 2;
    let span = cells.w * 2 + 4;
    let mut total = 0_u64;

    for cy in 0..cells.h {
        let y = cells.y + cy * 2;
        let rm2 = &data[(y - 2) * s + x0..(y - 2) * s + x0 + span];
        let rm1 = &data[(y - 1) * s + x0..(y - 1) * s + x0 + span];
        let r0 = &data[y * s + x0..y * s + x0 + span];
        let rp1 = &data[(y + 1) * s + x0..(y + 1) * s + x0 + span];
        let rp2 = &data[(y + 2) * s + x0..(y + 2) * s + x0 + span];
        let rp3 = &data[(y + 3) * s + x0..(y + 3) * s + x0 + span];
        let mut row_sum = 0_u32;

        for cx in 0..cells.w {
            let x = cx * 2;
            let center = i16::from(r0[x + 2])
                + i16::from(r0[x + 3])
                + i16::from(rp1[x + 2])
                + i16::from(rp1[x + 3]);
            let sides = i16::from(rm1[x + 2])
                + i16::from(rm1[x + 3])
                + i16::from(rp2[x + 2])
                + i16::from(rp2[x + 3])
                + i16::from(r0[x + 1])
                + i16::from(rp1[x + 1])
                + i16::from(r0[x + 4])
                + i16::from(rp1[x + 4]);
            let corners = i16::from(rm1[x + 1])
                + i16::from(rm1[x + 4])
                + i16::from(rp2[x + 1])
                + i16::from(rp2[x + 4]);
            let outer = i16::from(rm2[x + 1])
                + i16::from(rm2[x + 2])
                + i16::from(rm2[x + 3])
                + i16::from(rm2[x + 4])
                + i16::from(rp3[x + 1])
                + i16::from(rp3[x + 2])
                + i16::from(rp3[x + 3])
                + i16::from(rp3[x + 4])
                + i16::from(rm1[x])
                + i16::from(r0[x])
                + i16::from(rp1[x])
                + i16::from(rp2[x])
                + i16::from(rm1[x + 5])
                + i16::from(r0[x + 5])
                + i16::from(rp1[x + 5])
                + i16::from(rp2[x + 5]);

            let v = 12_i16 * center - 3_i16 * sides - 2_i16 * corners - outer;

            row_sum += u32::from(v.unsigned_abs());
        }

        total += u64::from(row_sum);
    }

    total
}

fn spatial_uhd_words(view: PlaneView<'_, u16>, cells: Rect) -> u64 {
    let data = view.data;
    let s = view.stride;
    let x0 = cells.x - 2;
    let span = cells.w * 2 + 4;
    let mut total = 0_u64;

    for cy in 0..cells.h {
        let y = cells.y + cy * 2;
        let rm2 = &data[(y - 2) * s + x0..(y - 2) * s + x0 + span];
        let rm1 = &data[(y - 1) * s + x0..(y - 1) * s + x0 + span];
        let r0 = &data[y * s + x0..y * s + x0 + span];
        let rp1 = &data[(y + 1) * s + x0..(y + 1) * s + x0 + span];
        let rp2 = &data[(y + 2) * s + x0..(y + 2) * s + x0 + span];
        let rp3 = &data[(y + 3) * s + x0..(y + 3) * s + x0 + span];
        let mut row_sum = 0_u64;

        for cx in 0..cells.w {
            let x = cx * 2;
            let center = i32::from(r0[x + 2])
                + i32::from(r0[x + 3])
                + i32::from(rp1[x + 2])
                + i32::from(rp1[x + 3]);
            let sides = i32::from(rm1[x + 2])
                + i32::from(rm1[x + 3])
                + i32::from(rp2[x + 2])
                + i32::from(rp2[x + 3])
                + i32::from(r0[x + 1])
                + i32::from(rp1[x + 1])
                + i32::from(r0[x + 4])
                + i32::from(rp1[x + 4]);
            let corners = i32::from(rm1[x + 1])
                + i32::from(rm1[x + 4])
                + i32::from(rp2[x + 1])
                + i32::from(rp2[x + 4]);
            let outer = i32::from(rm2[x + 1])
                + i32::from(rm2[x + 2])
                + i32::from(rm2[x + 3])
                + i32::from(rm2[x + 4])
                + i32::from(rp3[x + 1])
                + i32::from(rp3[x + 2])
                + i32::from(rp3[x + 3])
                + i32::from(rp3[x + 4])
                + i32::from(rm1[x])
                + i32::from(r0[x])
                + i32::from(rp1[x])
                + i32::from(rp2[x])
                + i32::from(rm1[x + 5])
                + i32::from(r0[x + 5])
                + i32::from(rp1[x + 5])
                + i32::from(rp2[x + 5]);

            let v = 12 * center - 3 * sides - 2 * corners - outer;

            row_sum += u64::from(v.unsigned_abs());
        }

        total += row_sum;
    }

    total
}

fn spatial_activity(
    plane: PlaneSlice<'_>,
    width: usize,
    height: usize,
    area: Rect,
) -> (u64, usize) {
    let x0 = area.x.max(1);
    let x1 = (area.x + area.w).min(width.saturating_sub(1));
    let y0 = area.y.max(1);
    let y1 = (area.y + area.h).min(height.saturating_sub(1));

    if x0 >= x1 || y0 >= y1 {
        return (0, 0);
    }

    let inner = Rect {
        x: x0,
        y: y0,
        w: x1 - x0,
        h: y1 - y0,
    };
    let sum = match plane {
        PlaneSlice::Bytes(view) => spatial_bytes(view, inner),
        PlaneSlice::Words(view) => spatial_words(view, inner),
    };

    (sum, inner.w * inner.h)
}

fn spatial_bytes(view: PlaneView<'_, u8>, area: Rect) -> u64 {
    let data = view.data;
    let stride = view.stride;
    let x0 = area.x;
    let x1 = area.x + area.w;
    let mut total = 0_u64;

    for y in area.y..area.y + area.h {
        let rm = (y - 1) * stride;
        let r0 = y * stride;
        let rp = (y + 1) * stride;

        let tl = &data[rm + x0 - 1..rm + x1 - 1];
        let t = &data[rm + x0..rm + x1];
        let tr = &data[rm + x0 + 1..rm + x1 + 1];
        let l = &data[r0 + x0 - 1..r0 + x1 - 1];
        let c = &data[r0 + x0..r0 + x1];
        let r = &data[r0 + x0 + 1..r0 + x1 + 1];
        let bl = &data[rp + x0 - 1..rp + x1 - 1];
        let b = &data[rp + x0..rp + x1];
        let br = &data[rp + x0 + 1..rp + x1 + 1];

        let mut row_sum = 0_u32;

        for i in 0..area.w {
            let v = 12_i16 * i16::from(c[i])
                - 2_i16 * (i16::from(l[i]) + i16::from(r[i]) + i16::from(t[i]) + i16::from(b[i]))
                - (i16::from(tl[i]) + i16::from(tr[i]) + i16::from(bl[i]) + i16::from(br[i]));

            row_sum += u32::from(v.unsigned_abs());
        }

        total += u64::from(row_sum);
    }

    total
}

fn spatial_words(view: PlaneView<'_, u16>, area: Rect) -> u64 {
    let data = view.data;
    let stride = view.stride;
    let x0 = area.x;
    let x1 = area.x + area.w;
    let mut total = 0_u64;

    for y in area.y..area.y + area.h {
        let rm = (y - 1) * stride;
        let r0 = y * stride;
        let rp = (y + 1) * stride;

        let tl = &data[rm + x0 - 1..rm + x1 - 1];
        let t = &data[rm + x0..rm + x1];
        let tr = &data[rm + x0 + 1..rm + x1 + 1];
        let l = &data[r0 + x0 - 1..r0 + x1 - 1];
        let c = &data[r0 + x0..r0 + x1];
        let r = &data[r0 + x0 + 1..r0 + x1 + 1];
        let bl = &data[rp + x0 - 1..rp + x1 - 1];
        let b = &data[rp + x0..rp + x1];
        let br = &data[rp + x0 + 1..rp + x1 + 1];

        let mut row_sum = 0_u32;

        for i in 0..area.w {
            let v = 12_i32 * i32::from(c[i])
                - 2_i32 * (i32::from(l[i]) + i32::from(r[i]) + i32::from(t[i]) + i32::from(b[i]))
                - (i32::from(tl[i]) + i32::from(tr[i]) + i32::from(bl[i]) + i32::from(br[i]));

            row_sum += v.unsigned_abs();
        }

        total += u64::from(row_sum);
    }

    total
}

fn temporal_activity(history: History<'_>, area: Rect, second_order: bool) -> u64 {
    match (history.cur, history.prev1, history.prev2, second_order) {
        (PlaneSlice::Bytes(c), None, _, _) => sum_bytes_block(c, area),
        (PlaneSlice::Bytes(c), Some(PlaneSlice::Bytes(p1)), _, false) => diff1_bytes(c, p1, area),

        (PlaneSlice::Bytes(c), Some(PlaneSlice::Bytes(p1)), None, true) => {
            diff2_bytes_first(c, p1, area)
        }

        (PlaneSlice::Bytes(c), Some(PlaneSlice::Bytes(p1)), Some(PlaneSlice::Bytes(p2)), true) => {
            diff2_bytes(c, p1, p2, area)
        }

        (PlaneSlice::Words(c), None, _, _) => sum_words_block(c, area),
        (PlaneSlice::Words(c), Some(PlaneSlice::Words(p1)), _, false) => diff1_words(c, p1, area),

        (PlaneSlice::Words(c), Some(PlaneSlice::Words(p1)), None, true) => {
            diff2_words_first(c, p1, area)
        }

        (PlaneSlice::Words(c), Some(PlaneSlice::Words(p1)), Some(PlaneSlice::Words(p2)), true) => {
            diff2_words(c, p1, p2, area)
        }

        _ => unreachable!(),
    }
}

fn sum_bytes_block(view: PlaneView<'_, u8>, area: Rect) -> u64 {
    let mut total = 0_u64;

    for y in area.y..area.y + area.h {
        let row = &view.data[y * view.stride + area.x..y * view.stride + area.x + area.w];
        let mut row_sum = 0_u32;

        for &v in row {
            row_sum += u32::from(v);
        }

        total += u64::from(row_sum);
    }

    total
}

fn diff1_bytes(c: PlaneView<'_, u8>, p1: PlaneView<'_, u8>, area: Rect) -> u64 {
    let mut total = 0_u64;

    for y in area.y..area.y + area.h {
        let rc = &c.data[y * c.stride + area.x..y * c.stride + area.x + area.w];
        let r1 = &p1.data[y * p1.stride + area.x..y * p1.stride + area.x + area.w];
        let mut row_sum = 0_u32;

        for i in 0..area.w {
            row_sum += u32::from(rc[i].abs_diff(r1[i]));
        }

        total += u64::from(row_sum);
    }

    total
}

fn diff2_bytes_first(c: PlaneView<'_, u8>, p1: PlaneView<'_, u8>, area: Rect) -> u64 {
    let mut total = 0_u64;

    for y in area.y..area.y + area.h {
        let rc = &c.data[y * c.stride + area.x..y * c.stride + area.x + area.w];
        let r1 = &p1.data[y * p1.stride + area.x..y * p1.stride + area.x + area.w];
        let mut row_sum = 0_u32;

        for i in 0..area.w {
            let v = i16::from(rc[i]) - 2_i16 * i16::from(r1[i]);

            row_sum += u32::from(v.unsigned_abs());
        }

        total += u64::from(row_sum);
    }

    total
}

fn diff2_bytes(
    c: PlaneView<'_, u8>,
    p1: PlaneView<'_, u8>,
    p2: PlaneView<'_, u8>,
    area: Rect,
) -> u64 {
    let mut total = 0_u64;

    for y in area.y..area.y + area.h {
        let rc = &c.data[y * c.stride + area.x..y * c.stride + area.x + area.w];
        let r1 = &p1.data[y * p1.stride + area.x..y * p1.stride + area.x + area.w];
        let r2 = &p2.data[y * p2.stride + area.x..y * p2.stride + area.x + area.w];
        let mut row_sum = 0_u32;

        for i in 0..area.w {
            let v = i16::from(rc[i]) - 2_i16 * i16::from(r1[i]) + i16::from(r2[i]);

            row_sum += u32::from(v.unsigned_abs());
        }

        total += u64::from(row_sum);
    }

    total
}

fn sum_words_block(view: PlaneView<'_, u16>, area: Rect) -> u64 {
    let mut total = 0_u64;

    for y in area.y..area.y + area.h {
        let row = &view.data[y * view.stride + area.x..y * view.stride + area.x + area.w];
        let mut row_sum = 0_u32;

        for &v in row {
            row_sum += u32::from(v);
        }

        total += u64::from(row_sum);
    }

    total
}

fn diff1_words(c: PlaneView<'_, u16>, p1: PlaneView<'_, u16>, area: Rect) -> u64 {
    let mut total = 0_u64;

    for y in area.y..area.y + area.h {
        let rc = &c.data[y * c.stride + area.x..y * c.stride + area.x + area.w];
        let r1 = &p1.data[y * p1.stride + area.x..y * p1.stride + area.x + area.w];
        let mut row_sum = 0_u32;

        for i in 0..area.w {
            row_sum += u32::from(rc[i].abs_diff(r1[i]));
        }

        total += u64::from(row_sum);
    }

    total
}

fn diff2_words_first(c: PlaneView<'_, u16>, p1: PlaneView<'_, u16>, area: Rect) -> u64 {
    let mut total = 0_u64;

    for y in area.y..area.y + area.h {
        let rc = &c.data[y * c.stride + area.x..y * c.stride + area.x + area.w];
        let r1 = &p1.data[y * p1.stride + area.x..y * p1.stride + area.x + area.w];
        let mut row_sum = 0_u32;

        for i in 0..area.w {
            let v = i32::from(rc[i]) - 2_i32 * i32::from(r1[i]);

            row_sum += v.unsigned_abs();
        }

        total += u64::from(row_sum);
    }

    total
}

fn diff2_words(
    c: PlaneView<'_, u16>,
    p1: PlaneView<'_, u16>,
    p2: PlaneView<'_, u16>,
    area: Rect,
) -> u64 {
    let mut total = 0_u64;

    for y in area.y..area.y + area.h {
        let rc = &c.data[y * c.stride + area.x..y * c.stride + area.x + area.w];
        let r1 = &p1.data[y * p1.stride + area.x..y * p1.stride + area.x + area.w];
        let r2 = &p2.data[y * p2.stride + area.x..y * p2.stride + area.x + area.w];
        let mut row_sum = 0_u32;

        for i in 0..area.w {
            let v = i32::from(rc[i]) - 2_i32 * i32::from(r1[i]) + i32::from(r2[i]);

            row_sum += v.unsigned_abs();
        }

        total += u64::from(row_sum);
    }

    total
}

fn block_sse(original: Picture<'_>, coded: Picture<'_>, luma: Rect, uv: Rect) -> (u64, u64, u64) {
    match (original.samples(), coded.samples()) {
        (Samples::Bytes(o), Samples::Bytes(c)) => (
            sse_bytes(o.y, c.y, luma),
            sse_bytes(o.u, c.u, uv),
            sse_bytes(o.v, c.v, uv),
        ),
        (Samples::Words(o), Samples::Words(c)) => (
            sse_words(o.y, c.y, luma),
            sse_words(o.u, c.u, uv),
            sse_words(o.v, c.v, uv),
        ),
        _ => unreachable!(),
    }
}

fn sse_bytes(a: PlaneView<'_, u8>, b: PlaneView<'_, u8>, area: Rect) -> u64 {
    let mut total = 0_u64;

    for y in area.y..area.y + area.h {
        let ra = &a.data[y * a.stride + area.x..y * a.stride + area.x + area.w];
        let rb = &b.data[y * b.stride + area.x..y * b.stride + area.x + area.w];
        let mut row_sum = 0_u32;

        for i in 0..area.w {
            let d = i32::from(ra[i]) - i32::from(rb[i]);

            row_sum += (d * d) as u32;
        }

        total += u64::from(row_sum);
    }

    total
}

fn sse_words(a: PlaneView<'_, u16>, b: PlaneView<'_, u16>, area: Rect) -> u64 {
    let mut total = 0_u64;

    for y in area.y..area.y + area.h {
        let ra = &a.data[y * a.stride + area.x..y * a.stride + area.x + area.w];
        let rb = &b.data[y * b.stride + area.x..y * b.stride + area.x + area.w];
        let mut row_sum = 0_u64;

        for i in 0..area.w {
            let d = i64::from(ra[i]) - i64::from(rb[i]);

            row_sum += (d * d) as u64;
        }

        total += row_sum;
    }

    total
}

fn downsample_bytes(view: PlaneView<'_, u8>, width: usize, height: usize) -> Vec<u16> {
    let dw = width / 2;
    let dh = height / 2;

    let mut out = vec![0_u16; dw * dh];

    for y in 0..dh {
        let (r0, _) =
            view.data[(2 * y) * view.stride..(2 * y) * view.stride + dw * 2].as_chunks::<2>();
        let (r1, _) = view.data[(2 * y + 1) * view.stride..(2 * y + 1) * view.stride + dw * 2]
            .as_chunks::<2>();
        let dst = &mut out[y * dw..(y + 1) * dw];

        for ((o, a), b) in dst.iter_mut().zip(r0).zip(r1) {
            *o = u16::from(a[0]) + u16::from(a[1]) + u16::from(b[0]) + u16::from(b[1]);
        }
    }

    out
}

fn downsample_words(view: PlaneView<'_, u16>, width: usize, height: usize) -> Vec<u16> {
    let dw = width / 2;
    let dh = height / 2;

    let mut out = vec![0_u16; dw * dh];

    for y in 0..dh {
        let (r0, _) =
            view.data[(2 * y) * view.stride..(2 * y) * view.stride + dw * 2].as_chunks::<2>();
        let (r1, _) = view.data[(2 * y + 1) * view.stride..(2 * y + 1) * view.stride + dw * 2]
            .as_chunks::<2>();
        let dst = &mut out[y * dw..(y + 1) * dw];

        for ((o, a), b) in dst.iter_mut().zip(r0).zip(r1) {
            *o = [a[1], b[0], b[1]]
                .into_iter()
                .fold(a[0], u16::saturating_add);
        }
    }

    out
}
