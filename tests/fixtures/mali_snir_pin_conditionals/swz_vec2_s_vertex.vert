precision mediump float;

attribute highp vec4 dEQP_Position;
attribute vec2 in0;
varying float out0;


void main()
{
    
    out0 = in0.s;
    gl_Position = dEQP_Position;

}
