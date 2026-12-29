precision mediump float;
varying vec2 v_uv;
uniform float u_time;
uniform vec3 u_line;
uniform vec3 u_fill;
vec2 seed(vec2 c) {
    vec2 k = vec2(dot(c, vec2(12.3, 45.6)), dot(c, vec2(78.9, 23.4)));
    return fract(sin(k) * 437.5);
}
void main() {
    vec2 p = v_uv * 8.0;
    vec2 cell = floor(p);
    vec2 f = p - cell;
    float first = 8.0;
    float second = 8.0;
    for (int y = -1; y <= 1; y++) {
        for (int x = -1; x <= 1; x++) {
            vec2 g = vec2(float(x), float(y));
            vec2 o = 0.5 + 0.5 * sin(u_time + 6.2831853 * seed(cell + g));
            float d = distance(g + o, f);
            if (d < first) {
                second = first;
                first = d;
            } else if (d < second) {
                second = d;
            }
        }
    }
    gl_FragColor = vec4(mix(u_line, u_fill, smoothstep(0.02, 0.08, second - first)), 1.0);
}
