attribute vec4 pos;
attribute vec2 p;
varying vec2 a;
void main() {
    a = p;
    gl_Position = pos;
}
