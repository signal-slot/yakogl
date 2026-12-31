attribute vec4 a;
attribute vec4 b;
varying mediump vec4 v;
void main() {
    v = a;
    gl_Position = b;
}
