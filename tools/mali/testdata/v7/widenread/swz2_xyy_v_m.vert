precision mediump float;
attribute vec4 pos;
attribute vec2 a;
varying vec4 w0;
uniform mat2 m2;
void main() {
    vec3 w = a.xyy;
    w0 = vec4(m2 * w.xz, 1.0, 1.0);
    gl_Position = pos;
}
