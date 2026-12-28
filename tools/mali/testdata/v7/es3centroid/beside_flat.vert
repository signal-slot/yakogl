#version 300 es
in highp vec4 a_position;
in highp vec4 a_c;
centroid out highp vec2 v; out highp vec2 w; flat out highp vec2 x; centroid out mediump float y;
void main(){ gl_Position=a_position; v=a_c.xy; w=a_c.zw; x=a_c.yx; y=a_c.x; }
