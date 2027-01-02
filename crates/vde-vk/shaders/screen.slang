#include "pq.slang"

struct Quad
{
    float4 area;
    float4 colour;
    float4 across_and_down;
    float2 origin;
    float corner;
    float round;
};

struct Look
{
    float4 rows[3];
    float2 size;
    uint curve;
    float parameter;
    float4 window;
    float window_corner;
    uint is_see_through;
    uint turn;
    float enlarged;
    float2 enlarged_from;
    uint keeps_plain_light;
    uint glass_at;
    uint turns_dark;
};

static const float3 BRIGHTNESS = float3(0.2627, 0.6780, 0.0593);

static const uint PREMULTIPLIED_OPTICAL = 1;
static const uint STRAIGHT = 2;

static const uint NOT_WITHIN_A_PART = 0xffffffffu;

static const uint FLAT = 0;
static const uint EDGE = 1;
static const uint SHADE = 2;
static const uint LIGHT = 3;
static const uint WEDGE = 4;
static const uint SATIN = 5;
static const uint DEEP = 6;

static const uint QUARTER = 1;
static const uint HALF = 2;
static const uint THREE_QUARTERS = 3;

static const uint SRGB = 0;
static const uint GAMMA = 1;
static const uint PQ = 2;
static const uint LINEAR = 3;
static const uint HLG = 4;
static const uint PARAMETRIC = 5;
static const uint TABLE = 6;
static const uint TABLE_POINTS = 33;
static const uint ENCODED_BY_TABLE = 4;
static const uint ENCODING_POINTS = 256;
static const float ALMOST_STRAIGHT = 2.4;
static const float GAMMA_OF_A_REFERENCE_DISPLAY = 2.2;

[[vk::push_constant]]
ConstantBuffer<Look> look;

[[vk::binding(0, 0)]]
StructuredBuffer<Quad> quads;
[[vk::binding(1, 0)]]
Texture2D<float4> light;
[[vk::binding(0, 1)]]
Sampler2D picture;
[[vk::binding(1, 1)]]
Sampler2D plane_of_colour;

struct Corner
{
    float4 position : SV_Position;
    float2 pixel : PIXEL;
    nointerpolation uint quad : QUAD;
};

float distance_to_box(float2 from_center, float2 half_size, float radius)
{
    float2 outside = abs(from_center) - half_size + radius;

    return length(max(outside, 0.0)) + min(max(outside.x, outside.y), 0.0) - radius;
}

float falling_from_above(float below, float reach)
{
    float left = saturate(1.0 - below / max(reach, 1.0));

    return left * left;
}

float noise_at(float2 at)
{
    return frac(52.9829189 * frac(dot(floor(at), float2(0.06711056, 0.00583715))));
}

float3 one_step_at(float3 light)
{
    return 2.2 * pow(max(light, 0.0), 0.545) / 255.0;
}

float wedge_distance(float2 from_center, float inner, float outer, float start, float sweep)
{
    static const float TAU = 6.28318530718;
    float radius = length(from_center);
    float radial = max(inner - radius, radius - outer);

    if (sweep >= TAU - 0.0005)
        return radial;

    float half_sweep = sweep * 0.5;
    float middle = start + half_sweep;
    float2 axis = float2(sin(middle), -cos(middle));
    float2 across = float2(cos(middle), sin(middle));
    float2 folded = float2(abs(dot(from_center, across)), dot(from_center, axis));
    float2 ray = float2(sin(half_sweep), cos(half_sweep));
    float side = folded.x * ray.y - folded.y * ray.x;
    float along = clamp(dot(folded, ray), inner, outer);
    float edge = length(folded - ray * along);

    return side <= 0.0 ? max(radial, -edge) : edge;
}

float rounded_wedge_distance(float2 from_center, float4 made, float corner, float aside)
{
    static const float TAU = 6.28318530718;
    float radius = length(from_center);
    float radial = max(made.x - radius, radius - made.y);

    if (made.w >= TAU - 0.0005)
        return radial;

    float half_sweep = made.w * 0.5;
    float middle = made.z + half_sweep;
    float2 axis = float2(sin(middle), -cos(middle));
    float2 across = float2(cos(middle), sin(middle));
    float2 folded = float2(abs(dot(from_center, across)), dot(from_center, axis));
    float2 ray = float2(sin(half_sweep), cos(half_sweep));
    float side = folded.x * ray.y - folded.y * ray.x;

    if (dot(folded, ray) < 0.0)
        side = side <= 0.0 ? -radius : radius;

    float2 outside = float2(radial, side + aside) + corner;

    return length(max(outside, 0.0)) + min(max(outside.x, outside.y), 0.0) - corner;
}

float4 around_a_wedge(Quad quad)
{
    static const float TAU = 6.28318530718;
    static const float SOFT_EDGE = 1.5;
    float4 made = quad.across_and_down;
    float2 center = quad.area.xy + quad.area.zw / 2.0;
    float2 lowest = float2(1e9);
    float2 highest = float2(-1e9);

    for (uint end = 0; end < 2; ++end)
    {
        float angle = made.z + made.w * float(end);
        float2 along = float2(sin(angle), -cos(angle));

        lowest = min(lowest, min(along * made.x, along * made.y));
        highest = max(highest, max(along * made.x, along * made.y));
    }

    for (uint side = 0; side < 4; ++side)
    {
        float angle = TAU / 4.0 * float(side);

        if (fmod(angle - made.z + TAU * 2.0, TAU) <= made.w)
        {
            float2 farthest = float2(sin(angle), -cos(angle)) * made.y;

            lowest = min(lowest, farthest);
            highest = max(highest, farthest);
        }
    }

    float2 from = max(center + lowest - SOFT_EDGE, quad.area.xy);
    float2 to = min(center + highest + SOFT_EDGE, quad.area.xy + quad.area.zw);

    return float4(from, max(to - from, 0.0));
}

float3 hlg_decoded(float3 signal, float covered)
{
    static const float A = 0.17883277;
    static const float B = 0.28466892;
    static const float C = 0.55991073;
    static const float OOTF_GAMMA = 1.2;

    float3 clipped = saturate(signal);
    float3 scene = select(
        clipped <= 0.5, clipped * clipped / 3.0, (exp((clipped - C) / A) + B) / 12.0) / covered;

    return scene * pow(dot(scene, BRIGHTNESS), OOTF_GAMMA - 1.0);
}

float parametric_channel(float signal, Quad curve)
{
    float clipped = saturate(signal);
    float gamma = curve.area.x;
    float scale = curve.area.y;
    float offset = curve.area.z;
    float slope = curve.area.w;
    float from = curve.colour.x;
    float above = curve.colour.y;
    float below = curve.colour.z;
    float light;

    if (clipped >= from)
    {
        float base = max(scale * clipped + offset, 0.0);

        light = base > 0.0 ? pow(base, gamma) + above : above;
    }
    else
    {
        light = slope * clipped + below;
    }

    return saturate(light);
}

float quad_word(Quad quad, uint slot)
{
    if (slot < 4)
        return quad.area[slot];

    if (slot < 8)
        return quad.colour[slot - 4];

    if (slot < 12)
        return quad.across_and_down[slot - 8];

    if (slot < 14)
        return quad.origin[slot - 12];

    return slot == 14 ? quad.corner : quad.round;
}

float table_point(uint base, uint channel, uint index)
{
    uint flat = channel * TABLE_POINTS + index;

    return quad_word(quads[base + (flat >> 4)], flat & 15u);
}

float table_tangent(uint base, uint channel, uint index)
{
    if (index == 0)
    {
        float y0 = table_point(base, channel, 0);
        float y1 = table_point(base, channel, 1);
        float y2 = table_point(base, channel, 2);
        float rise = y1 - y0;
        float guess = -1.5 * y0 + 2.0 * y1 - 0.5 * y2;

        return guess * rise <= 0.0 ? 0.0 : sign(rise) * min(abs(guess), 2.0 * abs(rise));
    }

    if (index == TABLE_POINTS - 1)
    {
        float y0 = table_point(base, channel, TABLE_POINTS - 3);
        float y1 = table_point(base, channel, TABLE_POINTS - 2);
        float y2 = table_point(base, channel, TABLE_POINTS - 1);
        float rise = y2 - y1;
        float guess = 1.5 * y2 - 2.0 * y1 + 0.5 * y0;

        return guess * rise <= 0.0 ? 0.0 : sign(rise) * min(abs(guess), 2.0 * abs(rise));
    }

    float left = table_point(base, channel, index) - table_point(base, channel, index - 1);
    float right = table_point(base, channel, index + 1) - table_point(base, channel, index);

    if (left * right <= 0.0)
        return 0.0;

    return sign(left) * min(0.5 * abs(left + right), 2.0 * min(abs(left), abs(right)));
}

float table_channel(float signal, uint base, uint channel)
{
    float at = saturate(signal) * float(TABLE_POINTS - 1);
    uint index = min(uint(floor(at)), TABLE_POINTS - 2);
    float share = at - float(index);
    float y0 = table_point(base, channel, index);
    float y1 = table_point(base, channel, index + 1);
    float m0 = table_tangent(base, channel, index);
    float m1 = table_tangent(base, channel, index + 1);
    float squared = share * share;
    float cubed = squared * share;

    return saturate(
        (2.0 * cubed - 3.0 * squared + 1.0) * y0
        + (cubed - 2.0 * squared + share) * m0
        + (-2.0 * cubed + 3.0 * squared) * y1
        + (cubed - squared) * m1);
}

float3 decoded(float3 signal, uint kind, float parameter, uint extra, float covered)
{
    if (kind == LINEAR)
        return signal / covered;

    if (kind == PQ)
        return pq_decoded(signal) / covered;

    if (kind == HLG)
        return hlg_decoded(signal, covered);

    if (kind == PARAMETRIC)
        return float3(
            parametric_channel(signal.r, quads[extra]),
            parametric_channel(signal.g, quads[extra + 1]),
            parametric_channel(signal.b, quads[extra + 2]))
            / covered;

    if (kind == TABLE)
    {
        float3 light;

        [loop]
        for (uint channel = 0; channel < 3; channel++)
            light[channel] = table_channel(signal[channel], extra, channel);

        return light / covered;
    }

    float3 bare = abs(signal);

    if (kind == GAMMA)
        return sign(signal) * pow(bare, parameter) / covered;

    return sign(signal)
        * select(bare <= 0.04045, bare / 12.92, pow((bare + 0.055) / 1.055, 2.4)) / covered;
}

float3 widened(float3 plain)
{
    return float3(
        dot(float3(0.6274039, 0.3292830, 0.0433131), plain),
        dot(float3(0.0690973, 0.9195404, 0.0113623), plain),
        dot(float3(0.0163914, 0.0880133, 0.8955953), plain));
}

float3 working_light(float3 kept)
{
    return look.keeps_plain_light != 0 ? widened(kept) : kept;
}

float3 rolled_off(float3 light, float from, float to)
{
    static const float TO_FRACTIONS = NITS_OF_A_WHITE / PQ_PEAK_NITS;

    float3 working = working_light(light);
    float brightest = max(working.r, max(working.g, working.b));
    float most = to / from;
    float knee = max(1.5 * most - 0.5, 0.0);
    float signal = min(pq_encoded(brightest * TO_FRACTIONS) / from, 1.0);

    if (signal <= knee)
        return light;

    float along = (signal - knee) / (1.0 - knee);
    float squared = along * along;
    float cubed = squared * along;
    float rolled = (2.0 * cubed - 3.0 * squared + 1.0) * knee
        + (cubed - 2.0 * squared + along) * (1.0 - knee) + (3.0 * squared - 2.0 * cubed) * most;

    return light * (pq_decoded(float3(rolled * from)).r / TO_FRACTIONS / brightest);
}

float3 light_as_described(float3 signal, uint at, float covered)
{
    Quad colours = quads[at];
    float3 light = decoded(signal, uint(colours.area.w), colours.colour.w, at + 1, covered);
    float3 row = float3(colours.across_and_down.xyz);
    float3 kept = float3(
        dot(colours.area.xyz, light), dot(colours.colour.xyz, light), dot(row, light));
    float from = colours.across_and_down.w;

    return from > 0.0 ? rolled_off(kept, from, colours.origin.x) : kept;
}

float3 untold_light(float3 shown)
{
    float3 plain = pow(shown, GAMMA_OF_A_REFERENCE_DISPLAY);

    return look.keeps_plain_light != 0 ? plain : widened(plain);
}

float within_box(float2 pixel, float2 at, float2 size, float corner)
{
    if (corner <= 0.0)
        return 1.0;

    return saturate(0.5 - distance_to_box(pixel - at - size / 2.0, size / 2.0, corner));
}

float within_the_window(float2 pixel, uint round)
{
    float in_window = within_box(pixel, look.window.xy, look.window.zw, look.window_corner);

    if (round == 0)
        return in_window;

    Quad whole = quads[round];

    return in_window * within_box(pixel, whole.area.xy, whole.area.zw, whole.corner);
}

float opacity_of(uint round)
{
    return round == 0 ? 1.0 : quads[round].colour.a;
}

float as_seen(float light)
{
    return pow(max(light, 0.0), 1.0 / GAMMA_OF_A_REFERENCE_DISPLAY);
}

float as_light(float seen)
{
    return pow(seen, GAMMA_OF_A_REFERENCE_DISPLAY);
}

float evened(float covered, float letter, float behind)
{
    if (abs(letter - behind) < 0.001)
        return covered;

    float mixed = as_light(lerp(as_seen(behind), as_seen(letter), covered));

    return saturate((mixed - behind) / (letter - behind));
}

float encoding_point(uint channel, uint index)
{
    uint flat = channel * ENCODING_POINTS + index;

    return quad_word(quads[uint(look.parameter) + (flat >> 4)], flat & 15u);
}

float encoded_by_table(float linear_light, uint channel)
{
    float at = pow(saturate(linear_light), 1.0 / ALMOST_STRAIGHT) * float(ENCODING_POINTS - 1);
    uint index = min(uint(floor(at)), ENCODING_POINTS - 2);

    return lerp(
        encoding_point(channel, index), encoding_point(channel, index + 1), at - float(index));
}

float encoded(float linear_light, uint channel)
{
    if (look.curve == LINEAR)
        return linear_light;

    if (look.curve == PQ)
        return pq_encoded(linear_light * look.parameter / PQ_PEAK_NITS);

    float shown = saturate(linear_light);

    if (look.curve == GAMMA)
        return pow(shown, 1.0 / look.parameter);

    if (look.curve == ENCODED_BY_TABLE)
        return encoded_by_table(shown, channel);

    return shown <= 0.0031308 ? shown * 12.92 : 1.055 * pow(shown, 1.0 / 2.4) - 0.055;
}

Corner corner_of(float4 area, uint vertex, uint instance)
{
    static const float2 CORNERS[6] = {
        float2(0, 0), float2(1, 0), float2(0, 1), float2(0, 1), float2(1, 0), float2(1, 1)
    };

    Corner corner;

    corner.pixel = area.xy + area.zw * CORNERS[vertex];
    corner.position = float4(corner.pixel / look.size * 2.0 - 1.0, 0.0, 1.0);
    corner.quad = instance;

    return corner;
}

[shader("vertex")]
Corner quad_corner(uint vertex : SV_VulkanVertexID, uint instance : SV_VulkanInstanceID)
{
    return corner_of(quads[instance].area, vertex, instance);
}

[shader("vertex")]
Corner shape_corner(uint vertex : SV_VulkanVertexID, uint instance : SV_VulkanInstanceID)
{
    Quad quad = quads[instance];
    bool is_a_wedge = uint(quad.origin.x) == WEDGE;

    return corner_of(is_a_wedge ? around_a_wedge(quad) : quad.area, vertex, instance);
}

float3 unpacked(float packed)
{
    uint whole = uint(packed);

    return float3(whole & 255u, (whole >> 8) & 255u, whole >> 16);
}

float3 signed_shares(float packed)
{
    return (unpacked(packed) - 127.0) / 127.0;
}

float3 lit_or_shaded(float3 seen, float share, float where)
{
    return lerp(seen, share > 0.0 ? 1.0 : 0.0, abs(share) * where);
}

float4 with_depth(Quad quad, float2 from_center, float2 half_size)
{
    static const float SOFT = 1.5;
    static const float SEEN_TO_LIGHT = 2.2;

    float4 made = quad.across_and_down;
    float3 edges = signed_shares(made.w);
    float3 measures = unpacked(quad.origin.y);
    float below = (measures.x - 127.0) / 127.0;
    float scale = measures.y / 32.0;
    float2 half_box = half_size - measures.z;

    float outwards = distance_to_box(from_center, half_box, quad.corner);
    float outwards_below =
        distance_to_box(from_center - float2(0.0, scale), half_box, quad.corner);
    float covered = saturate(0.5 - outwards);
    float down = saturate((from_center.y + half_box.y) / (2.0 * half_box.y));

    float3 seen = lerp(sqrt(made.xyz), sqrt(quad.colour.rgb), down);
    float soft = smoothstep(-SOFT * scale, SOFT * scale, outwards_below);

    seen = lit_or_shaded(seen, -edges.z, soft);
    seen = lit_or_shaded(
        seen, lerp(edges.x, edges.y, down), covered * saturate(outwards + 0.5 + max(scale, 1.0)));

    float3 colour = seen * seen;

    if (below == 0.0)
        return float4(colour, covered);

    if (below > 0.0)
    {
        float lip = saturate(0.5 - outwards_below) * (1.0 - covered);
        float resting = sqrt(quad.colour.g);
        float lit = lerp(resting, 1.0, below);
        float share = (lit * lit - quad.colour.g) / max(1.0 - quad.colour.g, 0.001);
        float shown = covered + lip * share;

        return float4((colour * covered + lip * share) / max(shown, 0.0001), shown);
    }

    float dark = 1.0 - pow(1.0 + below * (1.0 - soft), SEEN_TO_LIGHT);
    float shown = covered + (1.0 - covered) * dark;

    return float4(colour * covered / max(shown, 0.0001), shown);
}

[shader("fragment")]
float4 quad_pixel(Corner corner) : SV_Target
{
    Quad quad = quads[corner.quad];
    float2 half_size = quad.area.zw / 2.0;
    float2 within = corner.pixel - quad.area.xy;
    float2 from_center = within - half_size;
    uint round = uint(quad.round);
    float in_window = within_the_window(corner.pixel, round);
    float4 made = quad.across_and_down;
    uint kind = uint(quad.origin.x);
    float shown = quad.colour.a;
    float3 colour = quad.colour.rgb;

    if (kind == EDGE)
    {
        float light = made.y * falling_from_above(within.y + made.z, made.w);

        colour += (1.0 - colour) * light;
        shown = saturate(shown * (1.0 + light));

        float edge = distance_to_box(from_center, half_size, quad.corner);

        shown *= saturate(0.5 - edge) * saturate(0.5 + edge + made.x);
    }
    else if (kind == SHADE)
    {
        float reach = made.x;
        float outside = distance_to_box(from_center, half_size - reach, made.y);
        float near = saturate(1.0 - outside / reach);

        shown *= near * near * near;
        in_window = made.z > 0.0 ? 1.0 - in_window : in_window;
    }
    else if (kind == WEDGE)
    {
        static const float TAU = 6.28318530718;
        float inner = made.x;
        float outer = made.y;
        float start = made.z;
        float sweep = made.w;
        float distance = wedge_distance(from_center, inner, outer, start, sweep);
        float stroke = quad.origin.y;
        float dash = quad.corner;

        if (stroke > 0.0)
        {
            float rim = abs(distance + stroke * 0.5) - stroke * 0.5;

            shown *= saturate(0.5 - rim);

            if (dash > 0.0)
            {
                float radius = length(from_center);
                float radial = max(inner - radius, radius - outer);
                float angle = fmod(atan2(from_center.x, -from_center.y) - start + TAU * 2.0, TAU);
                float along = abs(radial) <= abs(distance) + 0.5 ? angle * radius : radius;
                float cycle = fmod(along, dash * 2.0);
                float on_dash = min(cycle, dash - cycle);

                shown *= saturate(on_dash + 0.5);
            }
        }
        else if (dash > 0.0 || stroke < 0.0)
        {
            shown *= saturate(0.5 - rounded_wedge_distance(from_center, made, dash, -stroke));
        }
        else
        {
            shown *= saturate(0.5 - distance);
        }
    }
    else if (kind != DEEP && quad.corner > 0.0)
    {
        shown *= saturate(0.5 - distance_to_box(from_center, half_size, quad.corner));
    }

    if (kind == LIGHT)
    {
        float away = made.y > 0.0 ? (within.x - made.x) / made.y : 0.0;
        bool is_in_a_gap = made.w > 0.0 && fmod(floor(within.x), made.w) >= made.z;

        shown *= is_in_a_gap ? 0.0 : exp(-away * away);
    }

    if (kind == SATIN)
    {
        colour = lerp(colour, made.xyz, falling_from_above(within.y + quad.origin.y, made.w));
        colour += one_step_at(colour) * (noise_at(within) - 0.5);
    }
    else if (kind == DEEP)
    {
        float4 deep = with_depth(quad, from_center, half_size);

        colour = deep.rgb + one_step_at(deep.rgb) * (noise_at(within) - 0.5);
        shown *= deep.a;
    }

    shown *= in_window * opacity_of(round);

    return float4(colour * shown, shown);
}

float4 covered_texel(int2 at, int2 last, float black, float stretch)
{
    float4 texel = picture.Load(int3(clamp(at, int2(0), last), 0));

    return float4((texel.rgb - black) * stretch * texel.a, texel.a);
}

float4 filtered_straight(float2 place, float2 texels, float black, float stretch)
{
    float2 exact = place * texels - 0.5;
    float2 share = frac(exact);
    int2 first = int2(floor(exact));
    int2 last = int2(texels) - 1;
    float4 upper = lerp(
        covered_texel(first, last, black, stretch),
        covered_texel(first + int2(1, 0), last, black, stretch),
        share.x);
    float4 lower = lerp(
        covered_texel(first + int2(0, 1), last, black, stretch),
        covered_texel(first + int2(1, 1), last, black, stretch),
        share.x);

    return lerp(upper, lower, share.y);
}

struct Between
{
    int2 first;
    int2 last;
    float2 share;

    __init(float2 place, float2 texels)
    {
        float2 exact = place * texels - 0.5;

        first = int2(floor(exact));
        last = int2(texels) - 1;
        share = frac(exact);
    }

    int3 beside(uint which)
    {
        return int3(clamp(first + int2(which & 1, which >> 1), int2(0), last), 0);
    }

    float share_of(uint which)
    {
        float across = (which & 1) != 0 ? share.x : 1.0 - share.x;
        float down = which > 1 ? share.y : 1.0 - share.y;

        return across * down;
    }
};

struct Looks
{
    bool is_shrunk;
    uint2 count;
    uint texels_in_each;
    float2 half_a_texel;

    __init(Quad quad, float2 texels)
    {
        static const float TEXELS_IN_A_LOOK = 2.0;
        static const float HARDLY = 1.0 / 64.0;
        static const float MOST_LOOKS = 8.0;

        float2 seen = float2(
            length(quad.across_and_down.xy * texels), length(quad.across_and_down.zw * texels));
        float2 texels_in_a_pixel = seen / quad.area.zw - HARDLY;

        half_a_texel = min(0.5 / seen, 0.5);
        is_shrunk = any(texels_in_a_pixel > 1.0);
        texels_in_each = is_shrunk ? 4 : 1;
        count = uint2(clamp(ceil(texels_in_a_pixel / TEXELS_IN_A_LOOK), 1.0, MOST_LOOKS));
    }

    float2 place_of(uint column, uint row, float2 pixel, Quad quad)
    {
        float2 beside = (float2(column, row) + 0.5) / float2(count) - 0.5;
        float2 place = clamp(
            (pixel + beside - quad.area.xy) / quad.area.zw, half_a_texel, 1.0 - half_a_texel);

        return quad.origin + place.x * quad.across_and_down.xy + place.y * quad.across_and_down.zw;
    }
};

float3 light_of_a_signal(float3 signal, float covered, Quad quad)
{
    uint colours = uint(quad.corner);

    return colours > 0 ? light_as_described(signal, colours, covered)
                       : untold_light(saturate(signal)) / covered;
}

float4 shown_over(float3 light, float alpha, float2 pixel, Quad quad)
{
    uint round = uint(quad.round);
    float shown = alpha * quad.colour.a * within_the_window(pixel, round) * opacity_of(round);

    return float4(light * shown, shown);
}

float4 found_in_a_picture(float2 at, float2 texels, Quad quad)
{
    float black = quad.colour.y;
    float stretch = quad.colour.z;

    if (uint(quad.colour.x) == STRAIGHT)
        return filtered_straight(at, texels, black, stretch);

    float4 texel = picture.SampleLevel(at, 0.0);

    return float4((texel.rgb - black) * stretch, texel.a);
}

struct Taken
{
    float3 signal;
    float covered;
    float alpha;

    __init(float4 found, Quad quad, bool is_straight)
    {
        bool is_optical = uint(quad.colour.x) == PREMULTIPLIED_OPTICAL;

        alpha = found.a;
        covered = is_optical ? found.a : 1.0;
        signal = is_optical || is_straight || found.a <= 0.0 ? found.rgb : found.rgb / found.a;
    }

    float4 light_of_what_says_nothing()
    {
        if (alpha <= 0.0)
            return float4(0.0);

        return float4(untold_light(saturate(signal)) / covered * alpha, alpha);
    }
};

Taken taken_from_a_texel(int3 at, Quad quad)
{
    float4 texel = picture.Load(at);
    float4 found = float4((texel.rgb - quad.colour.y) * quad.colour.z, texel.a);

    return Taken(found, quad, uint(quad.colour.x) == STRAIGHT);
}

float4 light_between(Between between, Quad quad)
{
    float4 upper = lerp(
        taken_from_a_texel(between.beside(0), quad).light_of_what_says_nothing(),
        taken_from_a_texel(between.beside(1), quad).light_of_what_says_nothing(),
        between.share.x);
    float4 lower = lerp(
        taken_from_a_texel(between.beside(2), quad).light_of_what_says_nothing(),
        taken_from_a_texel(between.beside(3), quad).light_of_what_says_nothing(),
        between.share.x);

    return lerp(upper, lower, between.share.y);
}

float4 shown_whole(float4 whole, float2 pixel, Quad quad)
{
    return whole.a <= 0.0 ? float4(0.0)
                          : shown_over(whole.rgb / whole.a, whole.a, pixel, quad);
}

[shader("fragment")]
float4 picture_pixel(Corner corner) : SV_Target
{
    Quad quad = quads[corner.quad];
    float2 texels;

    picture.GetDimensions(texels.x, texels.y);

    Looks looks = Looks(quad, texels);

    if (!looks.is_shrunk)
    {
        float2 at = looks.place_of(0, 0, corner.pixel, quad);
        Taken taken = Taken(found_in_a_picture(at, texels, quad), quad, false);

        if (taken.alpha <= 0.0)
            return float4(0.0);

        float3 light = untold_light(saturate(taken.signal)) / taken.covered;

        return shown_over(light, taken.alpha, corner.pixel, quad);
    }

    float4 whole = float4(0.0);

    [loop]
    for (uint one = 0; one < looks.count.x * looks.count.y; one++)
    {
        float2 at = looks.place_of(one % looks.count.x, one / looks.count.x, corner.pixel, quad);

        whole += light_between(Between(at, texels), quad);
    }

    return shown_whole(whole / float(looks.count.x * looks.count.y), corner.pixel, quad);
}

[shader("fragment")]
float4 told_picture_pixel(Corner corner) : SV_Target
{
    Quad quad = quads[corner.quad];
    uint colours = uint(quad.corner);
    float2 texels;

    picture.GetDimensions(texels.x, texels.y);

    Looks looks = Looks(quad, texels);
    float4 whole = float4(0.0);

    [loop]
    for (uint one = 0; one < looks.count.x * looks.count.y; one++)
    {
        float2 at = looks.place_of(one % looks.count.x, one / looks.count.x, corner.pixel, quad);
        Between between = Between(at, texels);

        [loop]
        for (uint beside = 0; beside < looks.texels_in_each; beside++)
        {
            Taken taken;
            float share = 1.0;

            if (looks.is_shrunk)
            {
                taken = taken_from_a_texel(between.beside(beside), quad);
                share = between.share_of(beside);
            }
            else
            {
                taken = Taken(found_in_a_picture(at, texels, quad), quad, false);
            }

            if (taken.alpha <= 0.0)
                continue;

            float3 light = light_as_described(taken.signal, colours, taken.covered);

            whole += float4(light * taken.alpha, taken.alpha) * share;
        }
    }

    return shown_whole(whole / float(looks.count.x * looks.count.y), corner.pixel, quad);
}

struct Planes
{
    float2 texels_of_colour;
    float2 moved;
    float2 first;
    float2 last;

    __init(Quad quad, float2 moved_by)
    {
        static const float HARDLY = 1.0 / 64.0;

        float2 opposite = quad.origin + quad.across_and_down.xy + quad.across_and_down.zw;

        plane_of_colour.GetDimensions(texels_of_colour.x, texels_of_colour.y);
        moved = moved_by;

        float2 begins = min(quad.origin, opposite) * texels_of_colour;
        float2 ends = max(quad.origin, opposite) * texels_of_colour;

        first = floor(begins + HARDLY) + 0.5;
        last = max(ceil(ends - HARDLY) - 0.5, first);
    }

    float2 colour_at(float2 at)
    {
        float2 of_colour = clamp(at * texels_of_colour + moved, first, last);

        return plane_of_colour.SampleLevel(of_colour / texels_of_colour, 0.0).rg;
    }
};

float3 signal_of_yuv(float3 found, Quad written)
{
    float3 lifted = float3(written.area.w, written.colour.w, written.across_and_down.w);
    float3 sample = found - lifted;

    return saturate(float3(
        dot(written.area.xyz, sample),
        dot(written.colour.xyz, sample),
        dot(written.across_and_down.xyz, sample)));
}

[shader("fragment")]
float4 yuv_pixel(Corner corner) : SV_Target
{
    Quad quad = quads[corner.quad];
    Quad written = quads[uint(quad.colour.x)];
    float2 texels;

    picture.GetDimensions(texels.x, texels.y);

    Planes planes = Planes(quad, written.origin);
    Looks looks = Looks(quad, texels);
    float3 whole = float3(0.0);

    [loop]
    for (uint one = 0; one < looks.count.x * looks.count.y; one++)
    {
        float2 at = looks.place_of(one % looks.count.x, one / looks.count.x, corner.pixel, quad);
        float2 colour = planes.colour_at(at);
        Between between = Between(at, texels);

        [loop]
        for (uint beside = 0; beside < looks.texels_in_each; beside++)
        {
            float luma = looks.is_shrunk ? picture.Load(between.beside(beside)).r
                                         : picture.SampleLevel(at, 0.0).r;
            float share = looks.is_shrunk ? between.share_of(beside) : 1.0;
            float3 signal = signal_of_yuv(float3(luma, colour), written);

            whole += light_of_a_signal(signal, 1.0, quad) * share;
        }
    }

    float3 light = whole / float(looks.count.x * looks.count.y);

    return shown_over(light, 1.0, corner.pixel, quad);
}

[shader("fragment")]
float4 letter_pixel(Corner corner) : SV_Target
{
    Quad quad = quads[corner.quad];
    float2 place = (corner.pixel - quad.area.xy) / quad.area.zw;
    float2 across = quad.across_and_down.xy;
    float2 down = quad.across_and_down.zw;
    float covered = picture.SampleLevel(quad.origin + place.x * across + place.y * down, 0.0).a;
    float shown = evened(covered, dot(working_light(quad.colour.rgb), BRIGHTNESS), quad.corner);

    uint round = uint(quad.round);

    shown *= quad.colour.a * within_the_window(corner.pixel, round) * opacity_of(round);

    return float4(quad.colour.rgb * shown, shown);
}

float2 mirrored_within(float2 at, float2 from, float2 to)
{
    float2 room = to - from;
    float2 beyond = fmod(abs(at - from), 2.0 * room);
    float2 within = room - abs(room - beyond);

    return from + clamp(within, 0.5, room - 0.5);
}

[shader("fragment")]
float4 blurred_pixel(Corner corner) : SV_Target
{
    Quad quad = quads[corner.quad];
    float2 along = quad.colour.xy;
    float spread = quad.colour.z;
    float reach = quad.colour.w;
    float2 from = quad.origin;
    float2 to = quad.across_and_down.xy;
    float2 at = corner.position.xy;
    float2 texels;

    picture.GetDimensions(texels.x, texels.y);

    float4 found = picture.SampleLevel(mirrored_within(at, from, to) / texels, 0.0);
    float whole = 1.0;

    for (float beside = 1.0; beside <= reach; beside += 2.0)
    {
        float near = exp(-beside * beside / (2.0 * spread * spread));
        float far = exp(-(beside + 1.0) * (beside + 1.0) / (2.0 * spread * spread));
        float both = near + far;
        float2 away = along * (beside + far / both);

        found += both * picture.SampleLevel(mirrored_within(at - away, from, to) / texels, 0.0);
        found += both * picture.SampleLevel(mirrored_within(at + away, from, to) / texels, 0.0);
        whole += 2.0 * both;
    }

    return found / whole;
}

float scattered(uint2 pixel)
{
    uint mixed = pixel.x * 1664525u + pixel.y * 1013904223u;

    mixed = (mixed ^ (mixed >> 16)) * 0x45d9f3bu;
    mixed = (mixed ^ (mixed >> 16)) * 0x45d9f3bu;

    return float((mixed ^ (mixed >> 16)) & 0xffffu) / 32767.5 - 1.0;
}

[shader("fragment")]
float4 pane_pixel(Corner corner) : SV_Target
{
    static const float OF_THE_LIGHT = 0.45;
    static const float IN_THE_DARK = 0.004;

    Quad quad = quads[corner.quad];
    float2 place = (corner.pixel - quad.area.xy) / quad.area.zw;
    float2 across = quad.across_and_down.xy;
    float2 down = quad.across_and_down.zw;
    float2 ends = quad.colour.yz;
    float2 at = min(quad.origin + place.x * across + place.y * down, ends);
    float4 found = picture.SampleLevel(at, 0.0);

    if (found.a <= 0.0)
        return float4(0.0);

    float3 light = found.rgb / found.a;
    float grain = quad.colour.x * scattered(uint2(corner.pixel));

    return shown_over(
        max(light + grain * (light * OF_THE_LIGHT + IN_THE_DARK), 0.0), found.a, corner.pixel, quad);
}

[shader("vertex")]
float4 screen_corner(uint vertex : SV_VulkanVertexID) : SV_Position
{
    return float4(float2(vertex & 1, vertex >> 1) * 4.0 - 1.0, 0.0, 1.0);
}

int2 upright(int2 shown)
{
    int2 last = int2(look.size) - 1;

    if (look.turn == QUARTER)
        return int2(last.x - shown.y, shown.x);

    if (look.turn == HALF)
        return last - shown;

    if (look.turn == THREE_QUARTERS)
        return int2(shown.y, last.y - shown.x);

    return shown;
}

float4 enlarged_light(int2 shown)
{
    float2 exact = look.enlarged_from + (float2(shown) + 0.5) / look.enlarged - 0.5;
    int2 first = int2(floor(exact));
    int2 last = int2(look.size) - 1;
    float crisp = 0.5 + 0.5 * look.enlarged;
    float2 share = saturate((exact - float2(first) - 0.5) * crisp + 0.5);
    float4 upper = lerp(
        light.Load(int3(clamp(first, int2(0), last), 0)),
        light.Load(int3(clamp(first + int2(1, 0), int2(0), last), 0)),
        share.x);
    float4 lower = lerp(
        light.Load(int3(clamp(first + int2(0, 1), int2(0), last), 0)),
        light.Load(int3(clamp(first + int2(1, 1), int2(0), last), 0)),
        share.x);

    return lerp(upper, lower, share.y);
}

float3 dithered(float3 display, float2 at, float levels)
{
    static const float AS_GOOD_AS_WHOLE = 0.15;

    float scattered = frac(52.9829189 * frac(dot(at, float2(0.06711056, 0.00583715))));
    float3 whole = round(display * levels);
    float3 beside = display * levels - whole;
    float3 counts = saturate((abs(beside) - AS_GOOD_AS_WHOLE) / (0.5 - AS_GOOD_AS_WHOLE)) * 0.5;

    return (whole + round(sign(beside) * counts + (scattered - 0.5) * 0.998)) / levels;
}

float3 turned_to_dark(float3 light)
{
    float3 seen = pow(max(light, 0.0), 1.0 / GAMMA_OF_A_REFERENCE_DISPLAY);
    float3 within = seen / max(1.0, max(seen.r, max(seen.g, seen.b)));
    float most = max(within.r, max(within.g, within.b));
    float least = min(within.r, min(within.g, within.b));

    return pow(saturate(within + 1.0 - most - least), GAMMA_OF_A_REFERENCE_DISPLAY);
}

float4 enlarged_and_turned(int2 shown)
{
    float4 found = look.enlarged > 1.0 ? enlarged_light(shown) : light.Load(int3(shown, 0));

    if (look.turns_dark == 0 || found.a <= 0.0)
        return found;

    return float4(turned_to_dark(found.rgb / found.a) * found.a, found.a);
}

float4 seen_through_the_glass(int2 shown)
{
    if (look.glass_at == NOT_WITHIN_A_PART)
        return enlarged_and_turned(shown);

    Quad part = quads[look.glass_at];
    float2 half_size = part.area.zw / 2.0;
    float away = distance_to_box(float2(shown) + 0.5 - part.area.xy - half_size, half_size, part.corner);
    float within = saturate(0.5 - away);

    if (within <= 0.0)
        return light.Load(int3(shown, 0));

    float4 found = enlarged_and_turned(shown);
    float rim = within * saturate(0.5 + away + part.colour.a);

    found = lerp(found, float4(untold_light(part.colour.rgb), 1.0), rim / within);

    return within >= 1.0 ? found : lerp(light.Load(int3(shown, 0)), found, within);
}

float4 corrected(float4 position, float levels)
{
    int2 shown = upright(int2(position.xy));
    float4 found = seen_through_the_glass(shown);
    float alpha = look.is_see_through != 0 ? found.a : 1.0;

    if (alpha <= 0.0)
        return float4(0.0);

    float3 working = found.rgb / alpha;
    float3 display = float3(
        dot(look.rows[0].rgb, working), dot(look.rows[1].rgb, working), dot(look.rows[2].rgb, working));

    float3 shown_as =
        float3(encoded(display.r, 0), encoded(display.g, 1), encoded(display.b, 2)) * alpha;

    return float4(levels > 0.0 ? dithered(shown_as, position.xy, levels) : shown_as, alpha);
}

[shader("fragment")]
float4 screen_pixel(float4 position : SV_Position) : SV_Target
{
    return corrected(position, 255.0);
}

[shader("fragment")]
float4 deep_screen_pixel(float4 position : SV_Position) : SV_Target
{
    return corrected(position, 1023.0);
}

[shader("fragment")]
float4 half_screen_pixel(float4 position : SV_Position) : SV_Target
{
    return corrected(position, 0.0);
}
