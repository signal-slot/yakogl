precision mediump float;
attribute highp vec4 dEQP_Position;
attribute float in0;

varying float var1;
varying float var2;

void main()
{
    var1 = in0;
    var2 = var1 + in0;
    gl_Position = dEQP_Position;

}
