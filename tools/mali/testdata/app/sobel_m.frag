precision mediump float;
varying vec2 v_uv;
uniform sampler2D u_tex;
uniform vec2 u_texel;
uniform float u_threshold;
float luma(vec2 o) {
    return dot(texture2D(u_tex, v_uv + o * u_texel).rgb, vec3(0.299, 0.587, 0.114));
}
void main() {
    float a = luma(vec2(-1.0, -1.0)), b = luma(vec2(0.0, -1.0)), c = luma(vec2(1.0, -1.0));
    float d = luma(vec2(-1.0, 0.0)), f = luma(vec2(1.0, 0.0));
    float g = luma(vec2(-1.0, 1.0)), h = luma(vec2(0.0, 1.0)), i = luma(vec2(1.0, 1.0));
    vec2 e = vec2(c + 2.0 * f + i - a - 2.0 * d - g, g + 2.0 * h + i - a - 2.0 * b - c);
    gl_FragColor = vec4(vec3(step(u_threshold, length(e))), 1.0);
}
