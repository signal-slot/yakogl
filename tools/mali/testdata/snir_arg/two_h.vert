attribute vec4 a_pos;
attribute vec4 a_v;
varying vec4 v;
void main() {
    v = a_v;
    gl_Position = a_pos;
}
