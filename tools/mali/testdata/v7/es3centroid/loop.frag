#version 300 es
precision mediump float;
layout(location=0) out mediump vec4 o;
centroid in highp vec4 v;
uniform highp int n;
void main(){ o=vec4(0.0); for(int i=0;i<n;i++) o+=v*float(i); }
