use std::mem;

use vde_core::Rect;
use wayland_protocols::wp::text_input::zv3::server::{
    zwp_text_input_manager_v3::{self, ZwpTextInputManagerV3},
    zwp_text_input_v3::{self, ChangeCause, ContentHint, ContentPurpose, ZwpTextInputV3},
};
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, Resource, WEnum, backend::ClientId,
};

use super::{Shell, methods::News, surface::SurfaceId};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Surrounding {
    pub text: String,
    pub cursor: u32,
    pub anchor: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Written {
    pub surrounding: Option<Surrounding>,
    pub cause: ChangeCause,
    pub hint: ContentHint,
    pub purpose: ContentPurpose,
    pub caret: Option<Rect>,
}

#[derive(Debug, Default)]
struct Pending {
    is_enabled: Option<bool>,
    surrounding: Option<Surrounding>,
    cause: Option<ChangeCause>,
    content: Option<(ContentHint, ContentPurpose)>,
    caret: Option<Rect>,
}

#[derive(Debug)]
pub struct Field {
    pub raw: ZwpTextInputV3,
    pub commits: u32,
    pub on: Option<SurfaceId>,
    pub written: Option<Written>,
    pending: Pending,
}

#[derive(Debug, Default)]
pub struct Writing {
    fields: Vec<Field>,
}

impl Surrounding {
    fn checked(text: String, cursor: i32, anchor: i32) -> Option<Self> {
        let within = |at: i32| {
            let at = u32::try_from(at).ok()?;

            text.is_char_boundary(at as usize).then_some(at)
        };
        let (cursor, anchor) = (within(cursor)?, within(anchor)?);

        Some(Self {
            text,
            cursor,
            anchor,
        })
    }
}

impl Written {
    const fn untold() -> Self {
        Self {
            surrounding: None,
            cause: ChangeCause::InputMethod,
            hint: ContentHint::None,
            purpose: ContentPurpose::Normal,
            caret: None,
        }
    }

    pub const fn is_secret(&self) -> bool {
        matches!(self.purpose, ContentPurpose::Password | ContentPurpose::Pin)
            || self.hint.contains(ContentHint::HiddenText)
            || self.hint.contains(ContentHint::SensitiveData)
    }
}

impl Field {
    fn told_anew(raw: ZwpTextInputV3) -> Self {
        Self {
            raw,
            commits: 0,
            on: None,
            written: None,
            pending: Pending::default(),
        }
    }

    fn forget_what_was_said(&mut self) {
        self.written = None;
        self.pending = Pending::default();
    }

    fn commit(&mut self, is_another_enabled: bool) -> Option<News> {
        self.commits = self.commits.wrapping_add(1);

        let pending = mem::take(&mut self.pending);

        self.on?;

        let news = match pending.is_enabled {
            Some(true) if is_another_enabled => return None,

            Some(true) => {
                self.written = Some(Written::untold());
                News::Anew
            }

            Some(false) => {
                return self.written.take().map(|_| News::Changed);
            }

            None => News::Changed,
        };

        let written = self.written.as_mut()?;

        written.surrounding = pending.surrounding.or(written.surrounding.take());
        written.cause = pending.cause.unwrap_or(ChangeCause::InputMethod);
        (written.hint, written.purpose) =
            pending.content.unwrap_or((written.hint, written.purpose));
        written.caret = pending.caret.or(written.caret);
        Some(news)
    }
}

impl Shell {
    pub(super) fn field_written_into(&self) -> Option<&Field> {
        self.writing
            .fields
            .iter()
            .find(|field| field.on.is_some() && field.written.is_some())
    }

    pub(super) fn is_a_secret_field_written_into(&self) -> bool {
        self.writing
            .fields
            .iter()
            .filter(|field| field.on.is_some())
            .filter_map(|field| field.written.as_ref())
            .any(Written::is_secret)
    }

    pub(super) fn write_where_it_is_typed(&mut self) {
        let typed_into = self
            .seat
            .typed_into
            .and_then(|id| Some((id, &self.surfaces.get(&id)?.raw)));

        for field in &mut self.writing.fields {
            let wanted =
                typed_into.filter(|(_, surface)| surface.id().same_client_as(&field.raw.id()));

            if field.on == wanted.map(|(id, _)| id) {
                continue;
            }

            if let Some(before) = field.on.take().and_then(|id| self.surfaces.get(&id)) {
                field.raw.leave(&before.raw);
            }

            field.forget_what_was_said();

            if let Some((id, surface)) = wanted {
                field.raw.enter(surface);
                field.on = Some(id);
            }
        }

        self.tell_the_method(News::Looked);
    }

    pub(super) fn written_into(&self) -> Option<&Field> {
        if self.is_locked() {
            return None;
        }

        self.writing
            .fields
            .iter()
            .find(|field| field.on.is_some() && field.written.is_some())
    }

    pub(super) fn writes(&self, text: &str) -> bool {
        let Some(field) = self.written_into() else {
            return false;
        };

        field.raw.commit_string(Some(text.to_owned()));
        field.raw.done(field.commits);
        true
    }

    pub(super) fn field(&self, raw: &ZwpTextInputV3) -> Option<&Field> {
        self.writing.fields.iter().find(|field| field.raw == *raw)
    }

    fn pending_of(&mut self, raw: &ZwpTextInputV3) -> Option<&mut Pending> {
        self.writing
            .fields
            .iter_mut()
            .find(|field| field.raw == *raw)
            .map(|field| &mut field.pending)
    }

    fn commit_the_field(&mut self, raw: &ZwpTextInputV3) {
        let is_another_enabled = self
            .writing
            .fields
            .iter()
            .any(|field| field.raw != *raw && field.written.is_some());
        let news = self
            .writing
            .fields
            .iter_mut()
            .find(|field| field.raw == *raw)
            .and_then(|field| field.commit(is_another_enabled));

        if let Some(news) = news {
            self.tell_the_method(news);
        }

        self.heed_the_gates_of_remotes();
        self.heed_the_gates_of_macros();
    }
}

impl Dispatch<ZwpTextInputManagerV3, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        _: &ZwpTextInputManagerV3,
        request: zwp_text_input_manager_v3::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        if let zwp_text_input_manager_v3::Request::GetTextInput { id, .. } = request {
            let raw = data.init(id, ());

            shell.writing.fields.push(Field::told_anew(raw));
            shell.write_where_it_is_typed();
        }
    }
}

impl Dispatch<ZwpTextInputV3, ()> for Shell {
    fn request(
        shell: &mut Self,
        _: &Client,
        raw: &ZwpTextInputV3,
        request: zwp_text_input_v3::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        const FARTHEST: i32 = 1 << 24;

        if matches!(request, zwp_text_input_v3::Request::Commit) {
            shell.commit_the_field(raw);
            return;
        }

        let Some(pending) = shell.pending_of(raw) else {
            return;
        };

        match request {
            zwp_text_input_v3::Request::Enable => {
                *pending = Pending {
                    is_enabled: Some(true),
                    ..Pending::default()
                };
            }

            zwp_text_input_v3::Request::Disable => pending.is_enabled = Some(false),

            zwp_text_input_v3::Request::SetSurroundingText {
                text,
                cursor,
                anchor,
            } => pending.surrounding = Surrounding::checked(text, cursor, anchor),

            zwp_text_input_v3::Request::SetTextChangeCause { cause } => {
                pending.cause = cause.into_result().ok();
            }

            zwp_text_input_v3::Request::SetContentType { hint, purpose } => {
                let hint = match hint {
                    WEnum::Value(hint) => hint,
                    WEnum::Unknown(bits) => ContentHint::from_bits_truncate(bits),
                };

                pending.content = Some((
                    hint,
                    purpose.into_result().unwrap_or(ContentPurpose::Normal),
                ));
            }

            zwp_text_input_v3::Request::SetCursorRectangle {
                x,
                y,
                width,
                height,
            } => {
                pending.caret = Some(Rect::new(
                    x.clamp(-FARTHEST, FARTHEST),
                    y.clamp(-FARTHEST, FARTHEST),
                    width.clamp(0, FARTHEST),
                    height.clamp(0, FARTHEST),
                ));
            }

            _ => {}
        }
    }

    fn destroyed(shell: &mut Self, _: ClientId, raw: &ZwpTextInputV3, (): &()) {
        shell.writing.fields.retain(|field| field.raw != *raw);
        shell.tell_the_method(News::Looked);
    }
}
