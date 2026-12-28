#version 300 es
precision highp float; precision highp int;
flat in mediump int v; in highp vec4 w; layout(location=0) out mediump vec4 o; void main(){ gl_FragDepth=w.x*float(v); o=w; if(v>3) gl_FragDepth=0.5; }
