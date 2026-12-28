attribute highp vec4 dEQP_Position;
attribute vec3 in0;

varying mediump vec3 var;
void main()
{
    var = in0;
    gl_Position = dEQP_Position;

}
