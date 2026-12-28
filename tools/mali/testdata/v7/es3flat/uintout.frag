#version 300 es
precision highp float; precision highp int;
flat in highp uvec4 v; layout(location=0) out highp uvec4 o; void main(){ o=v; }
