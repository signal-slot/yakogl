precision mediump float;
attribute vec4 a;
varying vec4 c;
vec4 f(vec4 a) { return a * 0.5; }
void main() {
    vec4 v = a;
    c = v * f(mat4(1.0,0.0,0.0,0.0, 0.0,0.8,0.6,0.0, 0.0,-0.6,0.8,0.0, 0.1,0.2,0.3,1.0) * vec4(1.0,2.0,3.0,1.0));
    gl_Position = a;
}
