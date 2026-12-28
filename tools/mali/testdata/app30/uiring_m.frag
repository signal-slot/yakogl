precision mediump float;
varying vec2 v_local;
varying vec4 v_color;
uniform highp vec4 u_rect;
uniform float u_progress;
uniform float u_width;
uniform vec4 u_track;
void main() {
    vec2 p = v_local - u_rect.zw * 0.5;
    float radius = min(u_rect.z, u_rect.w) * 0.5 - u_width;
    float band = abs(length(p) - radius) - u_width * 0.5;
    float turn = atan(p.x, -p.y) / 6.2831853;
    if (turn < 0.0)
        turn += 1.0;
    vec4 c = turn <= u_progress ? v_color : u_track;
    gl_FragColor = c * (1.0 - smoothstep(-0.5, 0.5, band));
}
