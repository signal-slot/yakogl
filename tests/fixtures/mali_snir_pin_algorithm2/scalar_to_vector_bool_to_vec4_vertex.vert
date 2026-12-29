precision mediump float;
precision mediump int;

attribute highp vec4 dEQP_Position;
attribute float a_in0;
varying vec4 out0;


void main()
{
    bool in0 = bool(a_in0);

    out0 = vec4(in0);
    gl_Position = dEQP_Position;

}
