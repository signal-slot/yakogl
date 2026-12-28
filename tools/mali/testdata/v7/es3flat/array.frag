#version 300 es
precision highp float; precision highp int;
flat in highp float v[3]; layout(location=0) out highp vec4 o; void main(){ o=vec4(v[0],v[1],v[2],1.0); }
