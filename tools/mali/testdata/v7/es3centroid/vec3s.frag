#version 300 es
precision mediump float;
layout(location=0) out mediump vec4 o;
centroid in highp vec3 v; centroid in highp vec3 w;
void main(){ o=vec4(v*w,1.0); }
