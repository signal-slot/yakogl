attribute vec4 a;
varying vec4 v;
void main() {
    v = a;
    gl_Position = a;
}
