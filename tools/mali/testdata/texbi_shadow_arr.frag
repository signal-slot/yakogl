#version 300 es
/* A depth comparison of a 2D array (Bifrost: the comparator and the
 * rounded layer in staging words). One sampler: gl_ref binds no texture of
 * this type, so every sampler reads unit 0. */
precision mediump float;
uniform mediump sampler2DArrayShadow arr;
uniform float layer;
in vec2 v_xy;
layout(location = 0) out vec4 fragColor;
void main()
{
    vec2 uv = v_xy * 0.5 + 0.5;
    float a = texture(arr, vec4(uv, layer, 0.5));
    float b = texture(arr, vec4(uv.yx, layer + 1.0, 0.25));
    fragColor = vec4(a, b, a * b, 1.0);
}
