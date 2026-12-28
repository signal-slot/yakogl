attribute highp vec4 dEQP_Position;
attribute float in0;

varying mediump float var;
void main()
{
    var = in0;
    gl_Position = dEQP_Position;

}
