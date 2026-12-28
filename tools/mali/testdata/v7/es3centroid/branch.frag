#version 300 es
precision mediump float;
layout(location=0) out mediump vec4 o;
centroid in highp vec4 v;
uniform mediump float k;
void main(){ o=vec4(0.0); if(k>0.5) o=v*v; }
