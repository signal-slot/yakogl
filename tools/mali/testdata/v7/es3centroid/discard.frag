#version 300 es
precision mediump float;
layout(location=0) out mediump vec4 o;
centroid in highp vec4 v;
void main(){ if(v.x<0.5) discard; o=v; }
