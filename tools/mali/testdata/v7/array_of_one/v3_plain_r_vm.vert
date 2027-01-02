attribute vec4 a_pos;
varying vec4 v;
uniform mediump vec3 u[1];
uniform highp vec4 w;
uniform float k;
uniform int n;
void main() {
    vec4 r = vec4(0.0);
    r = vec4(u[n],1.0);
    v = r;
    gl_Position = a_pos;
}
