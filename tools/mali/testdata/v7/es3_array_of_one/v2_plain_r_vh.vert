#version 300 es
in vec4 a_pos;
out vec4 v;
uniform highp vec2 u[1];
uniform highp vec4 w;
uniform float k;
uniform int n;
void main() {
    vec4 r = vec4(0.0);
    r = vec4(u[n],u[n]);
    v = r;
    gl_Position = a_pos;
}
