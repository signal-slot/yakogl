attribute vec4 a;
attribute vec4 b;
varying mediump vec2 v2;
void main() {
    v2 = b.yx;
    gl_Position = a;
}
