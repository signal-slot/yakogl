attribute highp vec4 dEQP_Position;
attribute mat4 in0;

varying mediump mat4 var;
void main()
{
    var = in0;
    gl_Position = dEQP_Position;

}
