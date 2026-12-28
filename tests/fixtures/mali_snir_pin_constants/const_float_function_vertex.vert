precision mediump float;
attribute highp vec4 dEQP_Position;
varying float out0;

float func()
{
      const float theConstant = -0.012;
      return theConstant;
}
void main()
{
      out0 = func();
      gl_Position = dEQP_Position;

}
