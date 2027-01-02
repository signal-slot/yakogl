attribute vec4 a_pos;
uniform highp mat4 u[1];
uniform highp vec4 w;
varying highp vec4 q;
void main() {
    vec4 r = vec4(0.0);
    mat4 l = u[0]; r = vec4(l*w);
    q = r;
    gl_Position = a_pos;
}
