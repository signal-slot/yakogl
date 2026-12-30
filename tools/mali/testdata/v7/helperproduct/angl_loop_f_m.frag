precision mediump float;
varying vec4 v;
uniform vec4 u;
vec2 r(vec2 t, float a) {
    float c = cos(a);
    float s = sin(a);
    mat2 m = mat2(c, -s, s, c);
    return m * t;
}
void main() {
    vec2 p = v.xy;
    float s = 0.0;
    for (int i = 0; i < 3; i++) {
        s += p.x * 0.5;
        p = r(p, u.x);
    }
    gl_FragColor = vec4(s);
}
