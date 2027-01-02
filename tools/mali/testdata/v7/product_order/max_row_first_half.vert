attribute vec4 pos;
attribute vec4 c;
attribute vec4 d;
varying mediump vec4 v;
varying mediump vec4 w;
void main() {
    v = c;
    w = d;
    gl_Position = pos;
}
