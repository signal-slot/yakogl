attribute vec4 a;
attribute vec4 b;
varying highp vec4 v;
void main() {
    v = a;
    gl_Position = b;
}
