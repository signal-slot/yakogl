attribute vec4 pos;
attribute vec2 p;
attribute vec3 q;
varying vec2 a;
varying vec3 k;
void main() {
    a = p;
    k = q;
    gl_Position = pos;
}
