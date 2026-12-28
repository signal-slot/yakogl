attribute highp vec4 dEQP_Position;
attribute vec2 in0;

varying mediump vec2 var;
void main()
{
    var = in0;
    gl_Position = dEQP_Position;

}
