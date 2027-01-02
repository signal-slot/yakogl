attribute vec4 a_pos;
varying vec4 v;
uniform highp mat4 u[2];
uniform highp mat4 q;
uniform highp vec4 w;
uniform highp float k;
void main() {
    vec4 r = vec4(0.0);
    mat4 l = u[1]; r = w*l;
    v = r;
    gl_Position = a_pos;
}
