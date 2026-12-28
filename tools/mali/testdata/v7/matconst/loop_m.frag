precision mediump float;
varying vec4 v;
uniform float u;
void main() {
    vec2 p = v.xy;
    float s = 0.0;
    mat2 turn = mat2(0.8, 0.6, -0.6, 0.8);
    for (int i = 0; i < 3; i++) {
        p = turn * p;
        s += p.x * u;
    }
    gl_FragColor = vec4(s, p, 1.0);
}
