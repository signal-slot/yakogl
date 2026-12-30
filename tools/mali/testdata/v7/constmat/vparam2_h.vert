precision highp float;
attribute vec4 a;
varying vec4 c;
vec2 f(vec2 a) { return a * 0.5; }
void main() {
    vec4 v = a;
    c = v * vec4(f(mat2(0.8,0.6,-0.6,0.8) * vec2(1.0,2.0) + vec2(0.5)), f(mat2(0.8,0.6,-0.6,0.8) * vec2(1.0,2.0) + vec2(0.5)));
    gl_Position = a;
}
