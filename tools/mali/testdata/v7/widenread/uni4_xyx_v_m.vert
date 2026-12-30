precision mediump float;
attribute vec4 pos;
attribute vec2 a;
varying vec4 w0;
uniform mat4 m4;
void main() {
    vec4 w = a.xyxy;
    w0 = m4 * w;
    gl_Position = pos;
}
