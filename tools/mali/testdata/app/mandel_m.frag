precision mediump float;
varying vec2 v_uv;
uniform vec2 u_center;
uniform float u_zoom;
uniform vec3 u_phase;
int escape(vec2 c) {
    vec2 z = vec2(0.0);
    for (int i = 0; i < 48; i++) {
        z = vec2(z.x * z.x - z.y * z.y, 2.0 * z.x * z.y) + c;
        if (dot(z, z) > 4.0) return i;
    }
    return -1;
}
void main() {
    int n = escape(u_center + (v_uv - 0.5) * u_zoom);
    if (n < 0) {
        gl_FragColor = vec4(0.0, 0.0, 0.0, 1.0);
    } else {
        gl_FragColor = vec4(0.5 + 0.5 * cos(float(n) * 0.2 + u_phase), 1.0);
    }
}
