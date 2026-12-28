#version 300 es
in highp vec4 a_position;
in highp vec4 a_c;
centroid out highp vec4 v; out highp vec2 w;
uniform highp vec2 k;
void main(){ gl_Position=a_position; v=vec4(a_c.xyz,k.x); w=vec2(a_c.w,k.y); }
