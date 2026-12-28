#version 300 es
precision highp float; precision highp int;
flat in highp vec4 v; in highp vec4 w; layout(location=0) out highp vec4 o; void main(){ o=v+w; }
