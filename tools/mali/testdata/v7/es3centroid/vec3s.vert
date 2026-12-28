#version 300 es
in highp vec4 a_position;
in highp vec4 a_c;
centroid out highp vec3 v; centroid out highp vec3 w;
void main(){ gl_Position=a_position; v=a_c.xyz; w=a_c.yzw; }
