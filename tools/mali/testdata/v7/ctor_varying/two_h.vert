attribute vec4 a;
attribute vec4 b;
varying mediump vec2 v2;
varying highp vec4 vh;
void main() {
    v2 = b.yx;
    vh = b;
    gl_Position = a;
}
