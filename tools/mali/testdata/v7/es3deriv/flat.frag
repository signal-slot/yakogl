#version 300 es
precision highp float; precision highp int;
flat in highp float v; layout(location=0) out highp vec4 o; void main(){ o=vec4(dFdx(v)); }
