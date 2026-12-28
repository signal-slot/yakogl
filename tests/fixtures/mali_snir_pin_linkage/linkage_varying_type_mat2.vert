attribute highp vec4 dEQP_Position;
attribute mat2 in0;

varying mediump mat2 var;
void main()
{
    var = in0;
    gl_Position = dEQP_Position;

}
