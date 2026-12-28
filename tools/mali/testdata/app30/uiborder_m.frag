precision mediump float;
varying vec2 v_local;
varying vec4 v_color;
uniform highp vec4 u_rect;
uniform vec4 u_radii;
uniform float u_border;
uniform vec4 u_border_color;
uniform vec4 u_stop0;
uniform vec4 u_stop1;
uniform vec2 u_axis;
float edge(vec2 p, vec2 half_size, float r) {
    vec2 q = abs(p) - half_size + r;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
}
void main() {
    vec2 half_size = u_rect.zw * 0.5;
    vec2 p = v_local - half_size;
    float r = p.x < 0.0 ? (p.y < 0.0 ? u_radii.x : u_radii.w) : (p.y < 0.0 ? u_radii.y : u_radii.z);
    float outer = edge(p, half_size, r);
    float inner = edge(p, half_size - u_border, max(r - u_border, 0.0));
    float t = clamp(dot(v_local / u_rect.zw, u_axis), 0.0, 1.0);
    vec4 fill = mix(u_stop0, u_stop1, t) * v_color;
    vec4 c = mix(fill, u_border_color, clamp(inner + 0.5, 0.0, 1.0));
    gl_FragColor = c * clamp(0.5 - outer, 0.0, 1.0);
}
