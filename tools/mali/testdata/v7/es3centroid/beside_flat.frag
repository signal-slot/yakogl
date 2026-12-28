#version 300 es
precision mediump float;
layout(location=0) out mediump vec4 o;
centroid in highp vec2 v; in highp vec2 w; flat in highp vec2 x; centroid in mediump float y;
void main(){ o=vec4(v,w)+vec4(x,y,1.0); }
