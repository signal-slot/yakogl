precision mediump float;
varying vec4 v;
uniform vec4 u;
vec2 r(vec2 t) { return mat2(cos(0.5), sin(0.5), -sin(0.5), cos(0.5)) * t; }
void main() {
    vec2 p = v.xy;
    float s = 0.0;
    for (int i = 0; i < 3; i++) {
        s += p.x * 0.5;
        p = r(p);
    }
    gl_FragColor = vec4(s);
}
