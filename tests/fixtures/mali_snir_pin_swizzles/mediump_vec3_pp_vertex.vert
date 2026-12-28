precision mediump float;

attribute highp vec4 dEQP_Position;
attribute vec3 in0;
varying vec2 out0;


void main()
{
    
    out0 = in0.pp;
    gl_Position = dEQP_Position;

}
