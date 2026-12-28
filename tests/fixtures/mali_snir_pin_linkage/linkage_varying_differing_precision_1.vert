attribute highp vec4 dEQP_Position;
attribute float in0;

varying highp float var;
void main()
{
    var = in0;
    gl_Position = dEQP_Position;

}
