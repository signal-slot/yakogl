#version 300 es
in highp vec4 a_position;
in highp vec4 a_c;
centroid out highp vec4 v;
uniform highp vec4 k;
void main(){ gl_Position=a_position; v=a_c; }
