precision mediump float;
varying vec2 v_local;
varying vec4 v_color;
uniform highp vec4 u_rect;
uniform float u_sigma;
vec2 soft_step(vec2 x) {
    vec2 s = sign(x);
    vec2 a = abs(x);
    vec2 d = 1.0 + (0.278393 + (0.230389 + 0.078108 * (a * a)) * a) * a;
    d *= d;
    return s - s / (d * d);
}
void main() {
    float k = 0.70710678 / u_sigma;
    vec2 low = soft_step(v_local * k);
    vec2 high = soft_step((v_local - u_rect.zw) * k);
    vec2 cover = 0.5 * (low - high);
    gl_FragColor = v_color * (cover.x * cover.y);
}
