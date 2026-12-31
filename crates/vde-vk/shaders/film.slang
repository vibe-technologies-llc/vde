#include "pq.slang"

struct Part
{
    float2 origin;
    float2 step;
    int2 corner;
    int2 shown;
    int2 size;
};

interface Written
{
    static float3 lightness();
    static float blue_span();
    static float red_span();
    static float3 light_of(float3 signal);
    static float3 signal_of(float3 light);
    static void put_light(int2 pixel, float light);
    static void put_colour(uint2 pixel, float2 apart);
};

[[vk::push_constant]] Part part;

[[vk::binding(0)]] Sampler2D seen;
[[vk::binding(1)]] [format("r8")] RWTexture2D<float> luma;
[[vk::binding(2)]] [format("rg8")] RWTexture2D<float2> chroma;
[[vk::binding(3)]] [format("r16")] RWTexture2D<float> deep_luma;
[[vk::binding(4)]] [format("rg16")] RWTexture2D<float2> deep_chroma;

static const float HARDLY = 1.0 / 1024.0;

struct Bt709InEight : Written
{
    static float3 lightness() { return float3(0.2126, 0.7152, 0.0722); }
    static float blue_span() { return 1.8556; }
    static float red_span() { return 1.5748; }

    static float3 light_of(float3 signal)
    {
        return select(signal <= 0.04045, signal / 12.92, pow((signal + 0.055) / 1.055, 2.4));
    }

    static float3 signal_of(float3 light)
    {
        return select(light <= 0.0031308, light * 12.92, 1.055 * pow(light, 1.0 / 2.4) - 0.055);
    }

    static void put_light(int2 pixel, float light)
    {
        luma[pixel] = (16.0 + 219.0 * light) / 255.0;
    }

    static void put_colour(uint2 pixel, float2 apart)
    {
        chroma[pixel] = (128.0 + 224.0 * apart) / 255.0;
    }
};

struct Bt2020InTen : Written
{
    static const float STEP = 64.0 / 65535.0;

    static float3 lightness() { return float3(0.2627, 0.6780, 0.0593); }
    static float blue_span() { return 1.8814; }
    static float red_span() { return 1.4746; }

    static float3 light_of(float3 signal) { return pq_decoded(signal); }

    static float3 signal_of(float3 light)
    {
        return float3(pq_encoded(light.r), pq_encoded(light.g), pq_encoded(light.b));
    }

    static void put_light(int2 pixel, float light)
    {
        deep_luma[pixel] = round(64.0 + 876.0 * light) * STEP;
    }

    static void put_colour(uint2 pixel, float2 apart)
    {
        deep_chroma[pixel] = round(512.0 + 896.0 * apart) * STEP;
    }
};

float3 light_between<W : Written>(float2 at, float2 texels)
{
    float2 exact = at * texels - 0.5;
    float2 share = frac(exact);
    int2 first = int2(floor(exact));
    int2 last = int2(texels) - 1;
    float3 found[4];

    for (int which = 0; which < 4; which += 1)
    {
        int2 texel = clamp(first + int2(which & 1, which >> 1), int2(0), last);

        found[which] = W::light_of(seen.Load(int3(texel, 0)).rgb);
    }

    return lerp(lerp(found[0], found[1], share.x), lerp(found[2], found[3], share.x), share.y);
}

float3 mixed_in_light<W : Written>(int2 within, float2 texels, float2 texels_in_a_pixel)
{
    static const float TEXELS_IN_A_LOOK = 2.0;
    static const float MOST_LOOKS = 8.0;

    int2 count = int2(clamp(ceil(texels_in_a_pixel / TEXELS_IN_A_LOOK - HARDLY), 1.0, MOST_LOOKS));
    float3 whole = float3(0.0);

    [loop]
    for (int down = 0; down < count.y; down += 1)
    {
        [loop]
        for (int across = 0; across < count.x; across += 1)
        {
            float2 beside = (float2(across, down) + 0.5) / float2(count);
            float2 at = part.origin + (float2(within) + beside) * part.step;

            whole += light_between<W>(at, texels);
        }
    }

    return W::signal_of(whole / float(count.x * count.y));
}

float3 picture_at<W : Written>(int2 pixel)
{
    int2 within = clamp(pixel, int2(0), part.size - 1) - part.corner;

    if (any(within < 0) || any(within >= part.shown))
        return float3(0.0);

    float2 texels;

    seen.GetDimensions(texels.x, texels.y);

    float2 texels_in_a_pixel = part.step * texels;

    if (any(texels_in_a_pixel > 1.0 + HARDLY))
        return mixed_in_light<W>(within, texels, texels_in_a_pixel);

    return seen.SampleLevel(part.origin + (float2(within) + 0.5) * part.step, 0.0).rgb;
}

void part_as<W : Written>(uint2 at)
{
    int2 corner = int2(at) * 2;
    float3 whole = float3(0.0);

    for (int down = 0; down < 2; down += 1)
    {
        for (int across = -1; across < 2; across += 1)
        {
            int2 pixel = corner + int2(across, down);
            float3 colour = picture_at<W>(pixel);

            whole += colour * (across == 0 ? 0.25 : 0.125);

            if (across >= 0)
                W::put_light(pixel, dot(colour, W::lightness()));
        }
    }

    float light = dot(whole, W::lightness());

    float2 apart = float2((whole.b - light) / W::blue_span(), (whole.r - light) / W::red_span());

    W::put_colour(at, apart);
}

[shader("compute")]
[numthreads(8, 8, 1)]
void parted(uint3 at : SV_DispatchThreadID)
{
    part_as<Bt709InEight>(at.xy);
}

[shader("compute")]
[numthreads(8, 8, 1)]
void parted_deep(uint3 at : SV_DispatchThreadID)
{
    part_as<Bt2020InTen>(at.xy);
}
