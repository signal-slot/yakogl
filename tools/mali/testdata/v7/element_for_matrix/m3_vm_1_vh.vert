attribute vec4 a_pos;
varying vec4 v;
uniform highp mat3 u[1];
uniform highp mat3 q;
uniform highp vec4 w;
uniform highp float k;
void main() {
    vec4 r = vec4(0.0);
    r = vec4(w.xyz*u[0],1.0);
    v = r;
    gl_Position = a_pos;
}
