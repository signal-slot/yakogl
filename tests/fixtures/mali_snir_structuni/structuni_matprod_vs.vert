attribute highp vec4 a_position;
varying mediump vec4 v_color;
struct S { highp mat4 m; highp vec4 c; };
uniform S s;
void main() { gl_Position = s.m * a_position; v_color = s.c; }
