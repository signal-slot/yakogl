#version 300 es
/* Fetches from an unsigned 2D array, at LOD 0 and 1 (Bifrost: the U32
 * format and the fetch's layer and LOD words). One sampler, as
 * texbi_shadow_arr. */
precision highp float;
precision highp int;
uniform highp usampler2DArray arr;
uniform float layer;
in vec2 v_xy;
layout(location = 0) out vec4 fragColor;
void main()
{
    ivec2 p = ivec2((v_xy * 0.5 + 0.5) * 16.0);
    uvec4 a = texelFetch(arr, ivec3(p, int(layer)), 0);
    uvec4 b = texelFetch(arr, ivec3(p / 2, 1), 1);
    fragColor = vec4(vec2(a.xy) / 255.0, vec2(b.zw) / 255.0);
}
