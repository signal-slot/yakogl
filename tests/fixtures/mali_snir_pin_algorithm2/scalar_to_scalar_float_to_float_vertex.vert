precision mediump float;
precision mediump int;

attribute highp vec4 dEQP_Position;
attribute float in0;
varying float out0;


void main()
{
    
    out0 = float(in0);
    gl_Position = dEQP_Position;

}
