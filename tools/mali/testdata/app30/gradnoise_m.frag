precision mediump float;
varying vec2 v_uv;
uniform float u_time;
uniform vec2 u_dirs[8];
float corner(vec2 cell, vec2 off) {
    float h = mod(cell.x * 3.0 + cell.y * 5.0 + mod(cell.x * cell.y, 7.0), 8.0);
    return dot(u_dirs[int(h)], off);
}
float field(vec2 p) {
    vec2 cell = floor(p);
    vec2 f = fract(p);
    vec2 s = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    float a = corner(cell, f);
    float b = corner(cell + vec2(1.0, 0.0), f - vec2(1.0, 0.0));
    float c = corner(cell + vec2(0.0, 1.0), f - vec2(0.0, 1.0));
    float d = corner(cell + vec2(1.0, 1.0), f - vec2(1.0, 1.0));
    return mix(mix(a, b, s.x), mix(c, d, s.x), s.y);
}
void main() {
    float v = 0.5 + 0.5 * field(v_uv * 6.0 + vec2(u_time, 0.0));
    gl_FragColor = vec4(vec3(v), 1.0);
}
