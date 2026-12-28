attribute vec4 p;
varying vec4 v;
uniform mat4 m;
uniform float k;
void main() {
    v = p;
    gl_Position = m * p;
    gl_PointSize = clamp(k / gl_Position.w, 1.0, 64.0);
}
