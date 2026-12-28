attribute highp vec4 dEQP_Position;
attribute float in0;

varying lowp vec4 var;
void main()
{
    var = vec4(in0, 2.0*in0, -in0, -in0);
    gl_Position = dEQP_Position;

}
