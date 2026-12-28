#version 300 es
in highp vec4 a_position;
in highp vec4 a_c;
out highp vec2 v; out highp vec2 w;
void main(){ gl_Position=a_position; v=a_c.xy; w=a_c.zw; }
