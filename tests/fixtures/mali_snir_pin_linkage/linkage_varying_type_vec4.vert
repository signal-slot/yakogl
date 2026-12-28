attribute highp vec4 dEQP_Position;
attribute vec4 in0;

varying mediump vec4 var;
void main()
{
    var = in0;
    gl_Position = dEQP_Position;

}
