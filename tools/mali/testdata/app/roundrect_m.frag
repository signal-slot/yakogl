precision mediump float;
varying vec2 v_uv;
uniform vec2 u_size;
uniform vec4 u_radii;
uniform vec4 u_fill;
uniform vec4 u_border;
uniform float u_width;
float outside(vec2 p) {
    vec2 a = abs(p);
    float r;
    if (p.y < 0.0) {
        r = p.x < 0.0 ? u_radii.x : u_radii.y;
    } else {
        r = p.x < 0.0 ? u_radii.w : u_radii.z;
    }
    vec2 corner = u_size - vec2(r);
    if (a.x > corner.x && a.y > corner.y) return distance(a, corner) - r;
    return max(a.x - u_size.x, a.y - u_size.y);
}
void main() {
    float d = outside(v_uv);
    float inside = clamp(0.5 - d, 0.0, 1.0);
    float border = clamp(d + u_width + 0.5, 0.0, 1.0);
    vec4 c = u_fill * (1.0 - border) + u_border * border;
    gl_FragColor = vec4(c.rgb, 1.0) * (c.a * inside);
}
