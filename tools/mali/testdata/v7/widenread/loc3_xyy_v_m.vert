precision mediump float;
attribute vec4 pos;
attribute vec2 a;
varying vec4 w0;
uniform mat3 m3;
void main() {
    vec2 l = a * 2.0;
    vec3 w = l.xyy;
    w0 = vec4(m3 * w, 1.0);
    gl_Position = pos;
}
